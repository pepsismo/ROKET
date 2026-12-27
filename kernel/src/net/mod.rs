use alloc::collections::VecDeque;
use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::drivers::virtio_net::{self, MAX_ETH_FRAME};
use crate::error::KernelError;
use crate::object::{KernelObject, ObjectKind};
use crate::sync::spinlock::SpinLock;

pub const LOCAL_IP: [u8; 4] = [10, 0, 2, 15];
pub const LOOPBACK_IP: [u8; 4] = [127, 0, 0, 1];
pub const GATEWAY_IP: [u8; 4] = [10, 0, 2, 2];
pub const DNS_IP: [u8; 4] = [10, 0, 2, 3];
pub const GUESTFWD_HTTP_IP: [u8; 4] = [10, 0, 2, 100];
pub const NETMASK: [u8; 4] = [255, 255, 255, 0];

const ETH_HEADER_LEN: usize = 14;
const ETH_TYPE_IPV4: u16 = 0x0800;
const ETH_TYPE_ARP: u16 = 0x0806;

const ARP_PACKET_LEN: usize = 28;
const ARP_OPER_REQUEST: u16 = 1;
const ARP_OPER_REPLY: u16 = 2;

const IPV4_HEADER_LEN: usize = 20;
const IP_PROTO_ICMP: u8 = 1;
const IP_PROTO_TCP: u8 = 6;
const IP_PROTO_UDP: u8 = 17;

const ICMP_TYPE_ECHO_REPLY: u8 = 0;
const ICMP_TYPE_ECHO_REQUEST: u8 = 8;

const TCP_HEADER_LEN: usize = 20;
const TCP_FIN: u8 = 0x01;
const TCP_SYN: u8 = 0x02;
const TCP_RST: u8 = 0x04;
const TCP_PSH: u8 = 0x08;
const TCP_ACK: u8 = 0x10;
const TCP_MAX_CHUNK: usize = 1200;
const TCP_MAX_RX_STREAM: usize = 65_536;

const MAX_SOCKETS: usize = 64;
const MAX_QUEUED_DATAGRAMS: usize = 32;
const MAX_LOOPBACK_PACKETS: usize = 64;
pub const MAX_UDP_PAYLOAD: usize = MAX_ETH_FRAME - ETH_HEADER_LEN - IPV4_HEADER_LEN - 8;
const RECV_SPIN_LIMIT: u32 = 3_000_000;

/// Socket flavours supported by the neutral network core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocketKind {
    Udp,
    /// Unprivileged ICMP echo socket ("ping socket").
    Icmp,
    /// Connection-oriented TCP stream socket.
    Tcp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TcpState {
    Closed,
    Listen,
    SynSent,
    SynReceived,
    Established,
    PeerClosed,
    Reset,
}

struct TcpConn {
    state: TcpState,
    local_ip: [u8; 4],
    remote_ip: [u8; 4],
    remote_port: u16,
    snd_una: u32,
    snd_nxt: u32,
    rcv_nxt: u32,
    rx_stream: VecDeque<u8>,
    read_closed: bool,
    write_closed: bool,
    listen_backlog: usize,
    accept_queue: VecDeque<u32>,
    is_child: bool,
    accepted: bool,
}

impl TcpConn {
    fn new() -> Self {
        Self {
            state: TcpState::Closed,
            local_ip: LOCAL_IP,
            remote_ip: [0; 4],
            remote_port: 0,
            snd_una: 0,
            snd_nxt: 0,
            rcv_nxt: 0,
            rx_stream: VecDeque::new(),
            read_closed: false,
            write_closed: false,
            listen_backlog: 0,
            accept_queue: VecDeque::new(),
            is_child: false,
            accepted: false,
        }
    }
}

struct Datagram {
    ip: [u8; 4],
    port: u16,
    data: Vec<u8>,
}

struct Socket {
    id: u32,
    kind: SocketKind,
    /// Local UDP/TCP port or ICMP echo identifier (`0` = unassigned).
    port: u16,
    queue: VecDeque<Datagram>,
    tcp: TcpConn,
}

static ARP_CACHE: SpinLock<Vec<([u8; 4], [u8; 6])>> = SpinLock::new(Vec::new());
static SOCKETS: SpinLock<Vec<Socket>> = SpinLock::new(Vec::new());
static NEXT_SOCKET_ID: SpinLock<u32> = SpinLock::new(1);
static LOOPBACK_QUEUE: SpinLock<VecDeque<Vec<u8>>> = SpinLock::new(VecDeque::new());

#[inline]
fn is_local_ip(ip: [u8; 4]) -> bool {
    ip[0] == 127 || ip == LOCAL_IP
}

#[inline]
fn local_ip_for_dst(dst_ip: [u8; 4]) -> [u8; 4] {
    if dst_ip[0] == 127 {
        LOOPBACK_IP
    } else {
        LOCAL_IP
    }
}

fn be_u16(b: &[u8], off: usize) -> u16 {
    u16::from_be_bytes([b[off], b[off + 1]])
}

fn be_u32(b: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn put_be_u16(b: &mut [u8], off: usize, v: u16) {
    let bytes = v.to_be_bytes();
    b[off] = bytes[0];
    b[off + 1] = bytes[1];
}

fn put_be_u32(b: &mut [u8], off: usize, v: u32) {
    let bytes = v.to_be_bytes();
    b[off..off + 4].copy_from_slice(&bytes);
}

fn inet_checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut i = 0;
    while i + 1 < data.len() {
        sum += u32::from(u16::from_be_bytes([data[i], data[i + 1]]));
        i += 2;
    }
    if i < data.len() {
        sum += u32::from(data[i]) << 8;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

fn tcp_checksum(src_ip: [u8; 4], dst_ip: [u8; 4], tcp_seg: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    sum += u32::from(u16::from_be_bytes([src_ip[0], src_ip[1]]));
    sum += u32::from(u16::from_be_bytes([src_ip[2], src_ip[3]]));
    sum += u32::from(u16::from_be_bytes([dst_ip[0], dst_ip[1]]));
    sum += u32::from(u16::from_be_bytes([dst_ip[2], dst_ip[3]]));
    sum += u32::from(IP_PROTO_TCP);
    sum += tcp_seg.len() as u32;

    let mut i = 0;
    while i + 1 < tcp_seg.len() {
        sum += u32::from(u16::from_be_bytes([tcp_seg[i], tcp_seg[i + 1]]));
        i += 2;
    }
    if i < tcp_seg.len() {
        sum += u32::from(tcp_seg[i]) << 8;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

fn same_subnet(a: [u8; 4], b: [u8; 4]) -> bool {
    (0..4).all(|i| (a[i] & NETMASK[i]) == (b[i] & NETMASK[i]))
}

fn next_hop_for(dst_ip: [u8; 4]) -> [u8; 4] {
    if same_subnet(LOCAL_IP, dst_ip) {
        dst_ip
    } else {
        GATEWAY_IP
    }
}

fn arp_lookup(ip: [u8; 4]) -> Option<[u8; 6]> {
    ARP_CACHE
        .lock_irqsave()
        .iter()
        .find(|(k, _)| *k == ip)
        .map(|(_, mac)| *mac)
}

fn arp_insert(ip: [u8; 4], mac: [u8; 6]) {
    let mut cache = ARP_CACHE.lock_irqsave();
    if let Some(entry) = cache.iter_mut().find(|(k, _)| *k == ip) {
        entry.1 = mac;
    } else if cache.len() < 32 {
        cache.push((ip, mac));
    }
}

fn send_arp_packet(
    local_mac: [u8; 6],
    dst_mac: [u8; 6],
    oper: u16,
    target_mac: [u8; 6],
    target_ip: [u8; 4],
) -> Result<(), KernelError> {
    let mut frame = [0u8; ETH_HEADER_LEN + ARP_PACKET_LEN];
    frame[0..6].copy_from_slice(&dst_mac);
    frame[6..12].copy_from_slice(&local_mac);
    put_be_u16(&mut frame, 12, ETH_TYPE_ARP);

    let arp = &mut frame[ETH_HEADER_LEN..];
    put_be_u16(arp, 0, 1);
    put_be_u16(arp, 2, ETH_TYPE_IPV4);
    arp[4] = 6;
    arp[5] = 4;
    put_be_u16(arp, 6, oper);
    arp[8..14].copy_from_slice(&local_mac);
    arp[14..18].copy_from_slice(&LOCAL_IP);
    arp[18..24].copy_from_slice(&target_mac);
    arp[24..28].copy_from_slice(&target_ip);

    virtio_net::send_frame(&frame)
}

fn handle_arp_frame(local_mac: [u8; 6], payload: &[u8]) {
    if payload.len() < ARP_PACKET_LEN {
        return;
    }
    let htype = be_u16(payload, 0);
    let ptype = be_u16(payload, 2);
    let oper = be_u16(payload, 6);
    if htype != 1 || ptype != ETH_TYPE_IPV4 || payload[4] != 6 || payload[5] != 4 {
        return;
    }
    let mut sha = [0u8; 6];
    let mut spa = [0u8; 4];
    let mut tpa = [0u8; 4];
    sha.copy_from_slice(&payload[8..14]);
    spa.copy_from_slice(&payload[14..18]);
    tpa.copy_from_slice(&payload[24..28]);

    arp_insert(spa, sha);

    if oper == ARP_OPER_REQUEST && tpa == LOCAL_IP {
        let _ = send_arp_packet(local_mac, sha, ARP_OPER_REPLY, sha, spa);
    }
}

fn deliver(kind: SocketKind, port: u16, dgram: Datagram) {
    let mut socks = SOCKETS.lock_irqsave();
    if let Some(s) = socks
        .iter_mut()
        .find(|s| s.kind == kind && s.port == port && s.port != 0)
    {
        if s.queue.len() < MAX_QUEUED_DATAGRAMS {
            s.queue.push_back(dgram);
        }
    }
}

fn send_tcp_segment(
    dst_mac: [u8; 6],
    dst_ip: [u8; 4],
    src_port: u16,
    dst_port: u16,
    seq: u32,
    ack: u32,
    flags: u8,
    payload: &[u8],
) -> Result<(), KernelError> {
    let seg_len = TCP_HEADER_LEN + payload.len();
    if seg_len > MAX_ETH_FRAME - ETH_HEADER_LEN - IPV4_HEADER_LEN {
        return Err(KernelError::InvalidArgument);
    }
    let src_ip = local_ip_for_dst(dst_ip);
    let mut seg = Vec::with_capacity(seg_len);
    seg.resize(seg_len, 0);
    put_be_u16(&mut seg, 0, src_port);
    put_be_u16(&mut seg, 2, dst_port);
    put_be_u32(&mut seg, 4, seq);
    put_be_u32(&mut seg, 8, ack);
    seg[12] = ((TCP_HEADER_LEN / 4) as u8) << 4;
    seg[13] = flags;
    put_be_u16(&mut seg, 14, 16_384);
    put_be_u16(&mut seg, 16, 0);
    put_be_u16(&mut seg, 18, 0);
    if !payload.is_empty() {
        seg[TCP_HEADER_LEN..].copy_from_slice(payload);
    }
    let csum = tcp_checksum(src_ip, dst_ip, &seg);
    put_be_u16(&mut seg, 16, csum);
    send_ipv4_from(src_ip, dst_mac, dst_ip, IP_PROTO_TCP, &seg)
}

fn handle_tcp(src_mac: [u8; 6], src_ip: [u8; 4], dst_ip: [u8; 4], tcp: &[u8]) {
    if tcp.len() < TCP_HEADER_LEN {
        return;
    }
    let data_off = usize::from(tcp[12] >> 4) * 4;
    if data_off < TCP_HEADER_LEN || data_off > tcp.len() {
        return;
    }
    let src_port = be_u16(tcp, 0);
    let dst_port = be_u16(tcp, 2);
    let seg_seq = be_u32(tcp, 4);
    let seg_ack = be_u32(tcp, 8);
    let flags = tcp[13];
    let payload = &tcp[data_off..];

    let mut reply_to_send: Option<(u16, u32, u32, u8)> = None;
    {
        let mut socks = SOCKETS.lock_irqsave();
        if let Some(s) = socks.iter_mut().find(|s| {
            s.kind == SocketKind::Tcp
                && s.tcp.state != TcpState::Listen
                && s.port == dst_port
                && s.tcp.remote_ip == src_ip
                && s.tcp.remote_port == src_port
        }) {
            if (flags & TCP_RST) != 0 {
                s.tcp.state = TcpState::Reset;
                return;
            }

            match s.tcp.state {
                TcpState::SynSent => {
                    if (flags & (TCP_SYN | TCP_ACK)) == (TCP_SYN | TCP_ACK)
                        && seg_ack == s.tcp.snd_nxt
                    {
                        s.tcp.snd_una = seg_ack;
                        s.tcp.rcv_nxt = seg_seq.wrapping_add(1);
                        s.tcp.state = TcpState::Established;
                        reply_to_send = Some((s.port, s.tcp.snd_nxt, s.tcp.rcv_nxt, TCP_ACK));
                    }
                }
                TcpState::SynReceived => {
                    if (flags & TCP_SYN) != 0 && (flags & TCP_ACK) == 0 {
                        reply_to_send =
                            Some((s.port, s.tcp.snd_una, s.tcp.rcv_nxt, TCP_SYN | TCP_ACK));
                    } else if (flags & TCP_ACK) != 0 && seg_ack == s.tcp.snd_nxt {
                        s.tcp.snd_una = seg_ack;
                        s.tcp.state = TcpState::Established;
                        if seg_seq == s.tcp.rcv_nxt {
                            if !payload.is_empty() {
                                let space =
                                    TCP_MAX_RX_STREAM.saturating_sub(s.tcp.rx_stream.len());
                                let take = payload.len().min(space);
                                for &b in &payload[..take] {
                                    s.tcp.rx_stream.push_back(b);
                                }
                                s.tcp.rcv_nxt = s.tcp.rcv_nxt.wrapping_add(take as u32);
                            }
                            if (flags & TCP_FIN) != 0 {
                                s.tcp.rcv_nxt = s.tcp.rcv_nxt.wrapping_add(1);
                                s.tcp.state = TcpState::PeerClosed;
                            }
                            if !payload.is_empty() || (flags & TCP_FIN) != 0 {
                                reply_to_send =
                                    Some((s.port, s.tcp.snd_nxt, s.tcp.rcv_nxt, TCP_ACK));
                            }
                        }
                    }
                }
                TcpState::Established | TcpState::PeerClosed => {
                    if (flags & TCP_ACK) != 0 {
                        let acked = seg_ack.wrapping_sub(s.tcp.snd_una);
                        let in_flight = s.tcp.snd_nxt.wrapping_sub(s.tcp.snd_una);
                        if acked <= in_flight {
                            s.tcp.snd_una = seg_ack;
                        }
                    }

                    if seg_seq == s.tcp.rcv_nxt {
                        if !payload.is_empty() {
                            let space = TCP_MAX_RX_STREAM.saturating_sub(s.tcp.rx_stream.len());
                            let take = payload.len().min(space);
                            for &b in &payload[..take] {
                                s.tcp.rx_stream.push_back(b);
                            }
                            s.tcp.rcv_nxt = s.tcp.rcv_nxt.wrapping_add(take as u32);
                        }
                        if (flags & TCP_FIN) != 0 && s.tcp.state == TcpState::Established {
                            s.tcp.rcv_nxt = s.tcp.rcv_nxt.wrapping_add(1);
                            s.tcp.state = TcpState::PeerClosed;
                        }
                        if !payload.is_empty() || (flags & TCP_FIN) != 0 {
                            reply_to_send = Some((s.port, s.tcp.snd_nxt, s.tcp.rcv_nxt, TCP_ACK));
                        }
                    } else if !payload.is_empty() || (flags & TCP_FIN) != 0 {
                        reply_to_send = Some((s.port, s.tcp.snd_nxt, s.tcp.rcv_nxt, TCP_ACK));
                    }
                }
                _ => {}
            }
        } else if (flags & (TCP_SYN | TCP_ACK | TCP_RST)) == TCP_SYN
            && socks.len() < MAX_SOCKETS
            && let Some(listener_idx) = socks.iter().position(|s| {
                s.kind == SocketKind::Tcp && s.tcp.state == TcpState::Listen && s.port == dst_port
            })
        {
            if socks[listener_idx].tcp.accept_queue.len() < socks[listener_idx].tcp.listen_backlog {
                let child_id = {
                    let mut next = NEXT_SOCKET_ID.lock_irqsave();
                    let id = *next;
                    *next = next.wrapping_add(1).max(1);
                    id
                };
                let iss = 0x5060_7000u32.wrapping_add(child_id.wrapping_mul(0x1_0000));
                let rcv_nxt = seg_seq.wrapping_add(1);
                socks[listener_idx].tcp.accept_queue.push_back(child_id);
                let mut child_tcp = TcpConn::new();
                child_tcp.state = TcpState::SynReceived;
                child_tcp.local_ip = dst_ip;
                child_tcp.remote_ip = src_ip;
                child_tcp.remote_port = src_port;
                child_tcp.snd_una = iss;
                child_tcp.snd_nxt = iss.wrapping_add(1);
                child_tcp.rcv_nxt = rcv_nxt;
                child_tcp.is_child = true;
                child_tcp.accepted = false;
                socks.push(Socket {
                    id: child_id,
                    kind: SocketKind::Tcp,
                    port: dst_port,
                    queue: VecDeque::new(),
                    tcp: child_tcp,
                });
                reply_to_send = Some((dst_port, iss, rcv_nxt, TCP_SYN | TCP_ACK));
            }
        }
    }

    if let Some((lport, seq, ack, rflags)) = reply_to_send {
        let mac = if is_local_ip(src_ip) {
            [0x02, 0, 0, 0, 0, 1]
        } else {
            src_mac
        };
        let _ = send_tcp_segment(mac, src_ip, lport, src_port, seq, ack, rflags, &[]);
    }
}

fn handle_icmp(src_mac: [u8; 6], src_ip: [u8; 4], icmp: &[u8]) {
    if icmp.len() < 8 {
        return;
    }
    match icmp[0] {
        ICMP_TYPE_ECHO_REQUEST => {
            let mut reply = icmp.to_vec();
            reply[0] = ICMP_TYPE_ECHO_REPLY;
            put_be_u16(&mut reply, 2, 0);
            let csum = inet_checksum(&reply);
            put_be_u16(&mut reply, 2, csum);
            let _ = send_ipv4(src_mac, src_ip, IP_PROTO_ICMP, &reply);
        }
        ICMP_TYPE_ECHO_REPLY => {
            let ident = be_u16(icmp, 4);
            deliver(
                SocketKind::Icmp,
                ident,
                Datagram {
                    ip: src_ip,
                    port: 0,
                    data: icmp.to_vec(),
                },
            );
        }
        _ => {}
    }
}

fn handle_ipv4(src_mac: [u8; 6], ip: &[u8]) {
    if ip.len() < IPV4_HEADER_LEN || (ip[0] >> 4) != 4 {
        return;
    }
    let ihl = usize::from(ip[0] & 0x0F) * 4;
    let total_len = usize::from(be_u16(ip, 2));
    if ihl < IPV4_HEADER_LEN || total_len < ihl || total_len > ip.len() {
        return;
    }
    let mut src_ip = [0u8; 4];
    let mut dst_ip = [0u8; 4];
    src_ip.copy_from_slice(&ip[12..16]);
    dst_ip.copy_from_slice(&ip[16..20]);
    if !is_local_ip(dst_ip) {
        return;
    }
    let body = &ip[ihl..total_len];
    match ip[9] {
        IP_PROTO_ICMP => handle_icmp(src_mac, src_ip, body),
        IP_PROTO_TCP => handle_tcp(src_mac, src_ip, dst_ip, body),
        IP_PROTO_UDP => {
            if body.len() < 8 {
                return;
            }
            let src_port = be_u16(body, 0);
            let dst_port = be_u16(body, 2);
            let udp_len = usize::from(be_u16(body, 4));
            if udp_len < 8 || udp_len > body.len() {
                return;
            }
            deliver(
                SocketKind::Udp,
                dst_port,
                Datagram {
                    ip: src_ip,
                    port: src_port,
                    data: body[8..udp_len].to_vec(),
                },
            );
        }
        _ => {}
    }
}

/// Drains pending loopback and NIC RX frames and dispatches ARP / ICMP / UDP / TCP.
pub fn poll() {
    for _ in 0..32 {
        let pkt_opt = LOOPBACK_QUEUE.lock_irqsave().pop_front();
        let Some(pkt) = pkt_opt else {
            break;
        };
        handle_ipv4([0x02, 0, 0, 0, 0, 1], &pkt);
    }

    let Some(local_mac) = virtio_net::mac_address() else {
        return;
    };
    let mut buf = [0u8; MAX_ETH_FRAME];
    for _ in 0..16 {
        let len = match virtio_net::poll_frame(&mut buf) {
            Ok(Some(len)) => len,
            _ => break,
        };
        if len < ETH_HEADER_LEN {
            continue;
        }
        let mut src_mac = [0u8; 6];
        src_mac.copy_from_slice(&buf[6..12]);
        match be_u16(&buf, 12) {
            ETH_TYPE_ARP => handle_arp_frame(local_mac, &buf[ETH_HEADER_LEN..len]),
            ETH_TYPE_IPV4 => {
                arp_insert_from_ipv4(src_mac, &buf[ETH_HEADER_LEN..len]);
                handle_ipv4(src_mac, &buf[ETH_HEADER_LEN..len]);
            }
            _ => {}
        }
    }
}

fn arp_insert_from_ipv4(src_mac: [u8; 6], ip: &[u8]) {
    if ip.len() >= IPV4_HEADER_LEN {
        let mut src_ip = [0u8; 4];
        src_ip.copy_from_slice(&ip[12..16]);
        if same_subnet(LOCAL_IP, src_ip) {
            arp_insert(src_ip, src_mac);
        }
    }
}

/// Resolves an IPv4 address to an Ethernet MAC address via ARP.
pub fn arp_resolve(target_ip: [u8; 4]) -> Result<[u8; 6], KernelError> {
    if let Some(mac) = arp_lookup(target_ip) {
        return Ok(mac);
    }
    let local_mac = virtio_net::mac_address().ok_or(KernelError::NotFound)?;

    for _attempt in 0..3 {
        send_arp_packet(local_mac, [0xFF; 6], ARP_OPER_REQUEST, [0x00; 6], target_ip)?;
        for _ in 0..500_000u32 {
            poll();
            if let Some(mac) = arp_lookup(target_ip) {
                return Ok(mac);
            }
            core::hint::spin_loop();
        }
    }
    Err(KernelError::IoError)
}

fn resolve_dst_mac(dst_ip: [u8; 4]) -> Result<[u8; 6], KernelError> {
    if is_local_ip(dst_ip) {
        return Ok([0x02, 0, 0, 0, 0, 1]);
    }
    arp_resolve(next_hop_for(dst_ip))
}

fn send_ipv4(
    dst_mac: [u8; 6],
    dst_ip: [u8; 4],
    proto: u8,
    payload: &[u8],
) -> Result<(), KernelError> {
    send_ipv4_from(local_ip_for_dst(dst_ip), dst_mac, dst_ip, proto, payload)
}

fn send_ipv4_from(
    src_ip: [u8; 4],
    dst_mac: [u8; 6],
    dst_ip: [u8; 4],
    proto: u8,
    payload: &[u8],
) -> Result<(), KernelError> {
    let total_ip_len = IPV4_HEADER_LEN + payload.len();
    let total_frame_len = ETH_HEADER_LEN + total_ip_len;
    if total_frame_len > MAX_ETH_FRAME {
        return Err(KernelError::InvalidArgument);
    }

    if is_local_ip(dst_ip) {
        let mut pkt = Vec::with_capacity(total_ip_len);
        pkt.resize(total_ip_len, 0);
        pkt[0] = 0x45;
        put_be_u16(&mut pkt, 2, total_ip_len as u16);
        put_be_u16(&mut pkt, 4, 0x1234);
        put_be_u16(&mut pkt, 6, 0x4000);
        pkt[8] = 64;
        pkt[9] = proto;
        pkt[12..16].copy_from_slice(&src_ip);
        pkt[16..20].copy_from_slice(&dst_ip);
        let csum = inet_checksum(&pkt[..IPV4_HEADER_LEN]);
        put_be_u16(&mut pkt, 10, csum);
        pkt[IPV4_HEADER_LEN..].copy_from_slice(payload);
        let mut q = LOOPBACK_QUEUE.lock_irqsave();
        if q.len() >= MAX_LOOPBACK_PACKETS {
            return Err(KernelError::Busy);
        }
        q.push_back(pkt);
        return Ok(());
    }

    let local_mac = virtio_net::mac_address().ok_or(KernelError::NotFound)?;

    let mut frame = [0u8; MAX_ETH_FRAME];
    frame[0..6].copy_from_slice(&dst_mac);
    frame[6..12].copy_from_slice(&local_mac);
    put_be_u16(&mut frame, 12, ETH_TYPE_IPV4);

    let ip = &mut frame[ETH_HEADER_LEN..ETH_HEADER_LEN + IPV4_HEADER_LEN];
    ip[0] = 0x45;
    put_be_u16(ip, 2, total_ip_len as u16);
    put_be_u16(ip, 4, 0x1234);
    put_be_u16(ip, 6, 0x4000);
    ip[8] = 64;
    ip[9] = proto;
    ip[12..16].copy_from_slice(&src_ip);
    ip[16..20].copy_from_slice(&dst_ip);
    let csum = inet_checksum(ip);
    put_be_u16(ip, 10, csum);

    frame[ETH_HEADER_LEN + IPV4_HEADER_LEN..total_frame_len].copy_from_slice(payload);
    virtio_net::send_frame(&frame[..total_frame_len])
}

// ---------------------------------------------------------------------------
// Datagram & TCP stream socket API (neutral; ABI translation in `subsystems/*`)
// ---------------------------------------------------------------------------

pub fn socket_open(kind: SocketKind) -> Result<u32, KernelError> {
    if virtio_net::mac_address().is_none() {
        return Err(KernelError::NotFound);
    }
    let mut socks = SOCKETS.lock_irqsave();
    if socks.len() >= MAX_SOCKETS {
        return Err(KernelError::OutOfMemory);
    }
    let id = {
        let mut next = NEXT_SOCKET_ID.lock_irqsave();
        let id = *next;
        *next = next.wrapping_add(1).max(1);
        id
    };
    let port = match kind {
        SocketKind::Udp | SocketKind::Tcp => 0,
        SocketKind::Icmp => 0x5000u16.wrapping_add(id as u16),
    };
    socks.push(Socket {
        id,
        kind,
        port,
        queue: VecDeque::new(),
        tcp: TcpConn::new(),
    });
    Ok(id)
}

pub fn socket_bind(id: u32, port: u16) -> Result<(), KernelError> {
    let mut socks = SOCKETS.lock_irqsave();
    let kind = socks
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.kind)
        .ok_or(KernelError::BadHandle)?;
    if kind == SocketKind::Icmp {
        return Err(KernelError::InvalidArgument);
    }
    let port = if port == 0 {
        40_000 + (id as u16 & 0x0FFF)
    } else {
        port
    };
    if socks
        .iter()
        .any(|s| s.id != id && s.kind == kind && s.port == port && !s.tcp.is_child)
    {
        return Err(KernelError::Busy);
    }
    if let Some(s) = socks.iter_mut().find(|s| s.id == id) {
        s.port = port;
    }
    Ok(())
}

fn alloc_ephemeral_tcp_port(socks: &[Socket], seed_id: u32) -> u16 {
    let base = 45_000u16;
    for step in 0..4096u16 {
        let candidate = base.wrapping_add(((seed_id as u16).wrapping_add(step)) & 0x0FFF);
        if !socks
            .iter()
            .any(|s| s.kind == SocketKind::Tcp && s.port == candidate)
        {
            return candidate;
        }
    }
    base.wrapping_add((seed_id as u16) & 0x0FFF)
}

pub fn socket_listen(id: u32, backlog: usize) -> Result<(), KernelError> {
    let mut socks = SOCKETS.lock_irqsave();
    let cur_port = {
        let s = socks
            .iter()
            .find(|s| s.id == id)
            .ok_or(KernelError::BadHandle)?;
        if s.kind != SocketKind::Tcp {
            return Err(KernelError::NotSupported);
        }
        if !matches!(s.tcp.state, TcpState::Closed | TcpState::Listen) {
            return Err(KernelError::InvalidArgument);
        }
        s.port
    };
    let assigned_port = if cur_port == 0 {
        alloc_ephemeral_tcp_port(&socks, id)
    } else {
        cur_port
    };
    if let Some(s) = socks.iter_mut().find(|s| s.id == id) {
        s.port = assigned_port;
        s.tcp.state = TcpState::Listen;
        s.tcp.listen_backlog = backlog.clamp(1, 16);
    }
    Ok(())
}

pub fn socket_accept(
    id: u32,
    nonblock: bool,
) -> Result<(SocketObject, [u8; 4], u16), KernelError> {
    for iter in 0..RECV_SPIN_LIMIT {
        poll();
        {
            let mut socks = SOCKETS.lock_irqsave();
            let listener_pos = socks
                .iter()
                .position(|s| s.id == id)
                .ok_or(KernelError::BadHandle)?;
            if socks[listener_pos].kind != SocketKind::Tcp {
                return Err(KernelError::NotSupported);
            }
            if socks[listener_pos].tcp.state != TcpState::Listen {
                return Err(KernelError::InvalidArgument);
            }

            // Drop any half-open child sockets that were RST before accept.
            let mut k = 0usize;
            while k < socks[listener_pos].tcp.accept_queue.len() {
                let cid = socks[listener_pos].tcp.accept_queue[k];
                let dead = socks
                    .iter()
                    .find(|c| c.id == cid)
                    .is_none_or(|c| c.tcp.state == TcpState::Reset);
                if dead {
                    socks[listener_pos].tcp.accept_queue.remove(k);
                    socks.retain(|c| c.id != cid);
                    let Some(new_pos) = socks.iter().position(|s| s.id == id) else {
                        return Err(KernelError::BadHandle);
                    };
                    if new_pos != listener_pos {
                        break;
                    }
                } else {
                    k += 1;
                }
            }

            let Some(listener_pos) = socks.iter().position(|s| s.id == id) else {
                return Err(KernelError::BadHandle);
            };
            let mut ready_q_idx = None;
            for (qi, &cid) in socks[listener_pos].tcp.accept_queue.iter().enumerate() {
                if socks.iter().any(|c| {
                    c.id == cid
                        && matches!(c.tcp.state, TcpState::Established | TcpState::PeerClosed)
                }) {
                    ready_q_idx = Some((qi, cid));
                    break;
                }
            }

            if let Some((qi, cid)) = ready_q_idx {
                socks[listener_pos].tcp.accept_queue.remove(qi);
                if let Some(child) = socks.iter_mut().find(|c| c.id == cid) {
                    child.tcp.accepted = true;
                    let rip = child.tcp.remote_ip;
                    let rport = child.tcp.remote_port;
                    return Ok((SocketObject { id: cid }, rip, rport));
                }
            }
        }

        if nonblock {
            return Err(KernelError::WouldBlock);
        }
        if (iter & 0x3F) == 0x3F {
            crate::task::yield_now();
        } else {
            core::hint::spin_loop();
        }
    }
    Err(KernelError::WouldBlock)
}

pub fn socket_connect(id: u32, dst_ip: [u8; 4], dst_port: u16) -> Result<(), KernelError> {
    if dst_port == 0 {
        return Err(KernelError::InvalidArgument);
    }
    let dst_mac = resolve_dst_mac(dst_ip)?;

    let (local_port, iss) = {
        let mut socks = SOCKETS.lock_irqsave();
        let cur_port = {
            let s = socks
                .iter()
                .find(|s| s.id == id)
                .ok_or(KernelError::BadHandle)?;
            if s.kind != SocketKind::Tcp {
                return Err(KernelError::NotSupported);
            }
            if s.tcp.state == TcpState::Listen {
                return Err(KernelError::InvalidArgument);
            }
            s.port
        };
        let assigned_port = if cur_port == 0 {
            alloc_ephemeral_tcp_port(&socks, id)
        } else {
            cur_port
        };
        let s = socks
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(KernelError::BadHandle)?;
        s.port = assigned_port;
        let iss = 0x1020_3000u32.wrapping_add(id.wrapping_mul(0x1_0000));
        s.tcp.state = TcpState::SynSent;
        s.tcp.local_ip = local_ip_for_dst(dst_ip);
        s.tcp.remote_ip = dst_ip;
        s.tcp.remote_port = dst_port;
        s.tcp.snd_una = iss;
        s.tcp.snd_nxt = iss.wrapping_add(1);
        s.tcp.rcv_nxt = 0;
        s.tcp.rx_stream.clear();
        s.tcp.read_closed = false;
        s.tcp.write_closed = false;
        (s.port, iss)
    };

    for _attempt in 0..3 {
        send_tcp_segment(dst_mac, dst_ip, local_port, dst_port, iss, 0, TCP_SYN, &[])?;
        for iter in 0..1_000_000u32 {
            poll();
            let st = SOCKETS
                .lock_irqsave()
                .iter()
                .find(|s| s.id == id)
                .map(|s| s.tcp.state);
            match st {
                Some(TcpState::Established) | Some(TcpState::PeerClosed) => return Ok(()),
                Some(TcpState::Reset) | None => return Err(KernelError::IoError),
                _ => {
                    if (iter & 0xFF) == 0xFF {
                        crate::task::yield_now();
                    } else {
                        core::hint::spin_loop();
                    }
                }
            }
        }
    }

    Err(KernelError::IoError)
}

pub fn socket_stream_write(id: u32, data: &[u8]) -> Result<usize, KernelError> {
    if data.is_empty() {
        return Ok(0);
    }
    let (dst_ip, dst_port, local_port) = {
        let socks = SOCKETS.lock_irqsave();
        let s = socks
            .iter()
            .find(|s| s.id == id)
            .ok_or(KernelError::BadHandle)?;
        if s.kind != SocketKind::Tcp {
            return Err(KernelError::NotSupported);
        }
        if s.tcp.write_closed {
            return Err(KernelError::BrokenPipe);
        }
        if s.tcp.state != TcpState::Established && s.tcp.state != TcpState::PeerClosed {
            return Err(KernelError::IoError);
        }
        (s.tcp.remote_ip, s.tcp.remote_port, s.port)
    };
    let dst_mac = resolve_dst_mac(dst_ip)?;

    let mut sent = 0usize;
    while sent < data.len() {
        let chunk = &data[sent..(sent + TCP_MAX_CHUNK).min(data.len())];
        let (seq, ack) = {
            let mut socks = SOCKETS.lock_irqsave();
            let s = socks
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or(KernelError::BadHandle)?;
            let seq = s.tcp.snd_nxt;
            s.tcp.snd_nxt = s.tcp.snd_nxt.wrapping_add(chunk.len() as u32);
            (seq, s.tcp.rcv_nxt)
        };

        let mut acked = false;
        for _attempt in 0..3 {
            let rcv_now = SOCKETS
                .lock_irqsave()
                .iter()
                .find(|s| s.id == id)
                .map_or(ack, |s| s.tcp.rcv_nxt);
            send_tcp_segment(
                dst_mac,
                dst_ip,
                local_port,
                dst_port,
                seq,
                rcv_now,
                TCP_PSH | TCP_ACK,
                chunk,
            )?;
            for iter in 0..800_000u32 {
                poll();
                let done = SOCKETS
                    .lock_irqsave()
                    .iter()
                    .find(|s| s.id == id)
                    .is_some_and(|s| s.tcp.snd_una == s.tcp.snd_nxt);
                if done {
                    acked = true;
                    break;
                }
                if (iter & 0xFF) == 0xFF {
                    crate::task::yield_now();
                } else {
                    core::hint::spin_loop();
                }
            }
            if acked {
                break;
            }
        }
        if !acked {
            return if sent > 0 {
                Ok(sent)
            } else {
                Err(KernelError::IoError)
            };
        }
        sent += chunk.len();
    }
    Ok(sent)
}

pub fn socket_stream_read(id: u32, out: &mut [u8]) -> Result<usize, KernelError> {
    if out.is_empty() {
        return Ok(0);
    }
    for iter in 0..RECV_SPIN_LIMIT {
        poll();
        {
            let mut socks = SOCKETS.lock_irqsave();
            let s = socks
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or(KernelError::BadHandle)?;
            if s.kind != SocketKind::Tcp {
                return Err(KernelError::NotSupported);
            }
            if s.tcp.read_closed {
                return Ok(0);
            }
            if !s.tcp.rx_stream.is_empty() {
                let n = s.tcp.rx_stream.len().min(out.len());
                for slot in out.iter_mut().take(n) {
                    *slot = s.tcp.rx_stream.pop_front().unwrap_or(0);
                }
                return Ok(n);
            }
            if s.tcp.state == TcpState::PeerClosed {
                return Ok(0);
            }
            if matches!(s.tcp.state, TcpState::Reset | TcpState::Closed | TcpState::Listen) {
                return Err(KernelError::IoError);
            }
        }
        if (iter & 0x3F) == 0x3F {
            crate::task::yield_now();
        } else {
            core::hint::spin_loop();
        }
    }
    Err(KernelError::WouldBlock)
}

pub fn socket_close(id: u32) {
    let mut unaccepted: Vec<u32> = Vec::new();
    let fin_info = {
        let mut socks = SOCKETS.lock_irqsave();
        if let Some(s) = socks.iter().find(|s| s.id == id)
            && s.tcp.state == TcpState::Listen
        {
            unaccepted.extend(s.tcp.accept_queue.iter().copied());
        }
        let info = socks.iter().find(|s| s.id == id).and_then(|s| {
            if s.kind == SocketKind::Tcp
                && !s.tcp.write_closed
                && (s.tcp.state == TcpState::Established || s.tcp.state == TcpState::PeerClosed)
            {
                Some((
                    s.tcp.remote_ip,
                    s.tcp.remote_port,
                    s.port,
                    s.tcp.snd_nxt,
                    s.tcp.rcv_nxt,
                ))
            } else {
                None
            }
        });
        socks.retain(|s| s.id != id);
        info
    };

    for cid in unaccepted {
        socket_close(cid);
    }

    if let Some((rip, rport, lport, seq, ack)) = fin_info {
        if let Ok(mac) = resolve_dst_mac(rip) {
            let _ = send_tcp_segment(mac, rip, lport, rport, seq, ack, TCP_FIN | TCP_ACK, &[]);
        }
    }
}

/// Returns the local `(ip, port)` of a socket (`0.0.0.0:0` if no port is assigned yet).
pub fn socket_local_addr(id: u32) -> Result<([u8; 4], u16), KernelError> {
    SOCKETS
        .lock_irqsave()
        .iter()
        .find(|s| s.id == id)
        .map(|s| {
            if s.port == 0 {
                ([0; 4], 0)
            } else if s.kind == SocketKind::Tcp
                && matches!(
                    s.tcp.state,
                    TcpState::SynSent
                        | TcpState::SynReceived
                        | TcpState::Established
                        | TcpState::PeerClosed
                )
            {
                (s.tcp.local_ip, s.port)
            } else {
                (LOCAL_IP, s.port)
            }
        })
        .ok_or(KernelError::BadHandle)
}

/// Returns the connected peer `(ip, port)`, or `NotConnected` for an unconnected TCP socket.
/// Datagram sockets are connectionless in this core and report `0.0.0.0:0`.
pub fn socket_peer_addr(id: u32) -> Result<([u8; 4], u16), KernelError> {
    SOCKETS
        .lock_irqsave()
        .iter()
        .find(|s| s.id == id)
        .and_then(|s| match s.kind {
            SocketKind::Tcp => {
                if (s.tcp.state == TcpState::Established || s.tcp.state == TcpState::PeerClosed)
                    && s.tcp.remote_port != 0
                {
                    Some(Ok((s.tcp.remote_ip, s.tcp.remote_port)))
                } else {
                    Some(Err(KernelError::NotConnected))
                }
            }
            SocketKind::Udp | SocketKind::Icmp => Some(Ok(([0; 4], 0))),
        })
        .ok_or(KernelError::BadHandle)?
}

/// Shuts down one or both directions of a socket (`0=RD, 1=WR, 2=RDWR`).
pub fn socket_shutdown(id: u32, how: u8) -> Result<(), KernelError> {
    if how > 2 {
        return Err(KernelError::InvalidArgument);
    }
    let fin_info = {
        let mut socks = SOCKETS.lock_irqsave();
        let s = socks
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(KernelError::BadHandle)?;

        if s.kind == SocketKind::Tcp {
            if how == 0 || how == 2 {
                s.tcp.read_closed = true;
                s.tcp.rx_stream.clear();
            }
            if how == 1 || how == 2 {
                if !s.tcp.write_closed
                    && (s.tcp.state == TcpState::Established || s.tcp.state == TcpState::PeerClosed)
                {
                    s.tcp.write_closed = true;
                    Some((
                        s.tcp.remote_ip,
                        s.tcp.remote_port,
                        s.port,
                        s.tcp.snd_nxt,
                        s.tcp.rcv_nxt,
                    ))
                } else {
                    s.tcp.write_closed = true;
                    None
                }
            } else {
                None
            }
        } else {
            None
        }
    };

    if let Some((rip, rport, lport, seq, ack)) = fin_info {
        if let Ok(mac) = resolve_dst_mac(rip) {
            let _ = send_tcp_segment(mac, rip, lport, rport, seq, ack, TCP_FIN | TCP_ACK, &[]);
        }
    }
    Ok(())
}

pub fn socket_has_data(id: u32) -> bool {
    poll();
    let socks = SOCKETS.lock_irqsave();
    let Some(s) = socks.iter().find(|s| s.id == id) else {
        return false;
    };
    match s.kind {
        SocketKind::Tcp => {
            if s.tcp.state == TcpState::Listen {
                s.tcp.accept_queue.iter().any(|&cid| {
                    socks.iter().any(|c| {
                        c.id == cid
                            && matches!(c.tcp.state, TcpState::Established | TcpState::PeerClosed)
                    })
                })
            } else {
                !s.tcp.rx_stream.is_empty() || s.tcp.state == TcpState::PeerClosed
            }
        }
        SocketKind::Udp | SocketKind::Icmp => !s.queue.is_empty(),
    }
}

pub fn socket_send_to(
    id: u32,
    dst_ip: [u8; 4],
    dst_port: u16,
    data: &[u8],
) -> Result<usize, KernelError> {
    let (kind, port) = {
        let mut socks = SOCKETS.lock_irqsave();
        let s = socks
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(KernelError::BadHandle)?;
        if s.kind == SocketKind::Tcp {
            drop(socks);
            return socket_stream_write(id, data);
        }
        if s.kind == SocketKind::Udp && s.port == 0 {
            s.port = 40_000 + (id as u16 & 0x0FFF);
        }
        (s.kind, s.port)
    };

    let dst_mac = resolve_dst_mac(dst_ip)?;
    match kind {
        SocketKind::Udp => {
            if data.len() > MAX_UDP_PAYLOAD {
                return Err(KernelError::InvalidArgument);
            }
            let udp_len = 8 + data.len();
            let mut udp = Vec::with_capacity(udp_len);
            udp.resize(udp_len, 0);
            put_be_u16(&mut udp, 0, port);
            put_be_u16(&mut udp, 2, dst_port);
            put_be_u16(&mut udp, 4, udp_len as u16);
            udp[8..].copy_from_slice(data);
            send_ipv4(dst_mac, dst_ip, IP_PROTO_UDP, &udp)?;
        }
        SocketKind::Icmp => {
            if data.len() < 8 || data.len() > MAX_UDP_PAYLOAD || data[0] != ICMP_TYPE_ECHO_REQUEST {
                return Err(KernelError::InvalidArgument);
            }
            let mut icmp = data.to_vec();
            put_be_u16(&mut icmp, 4, port);
            put_be_u16(&mut icmp, 2, 0);
            let csum = inet_checksum(&icmp);
            put_be_u16(&mut icmp, 2, csum);
            send_ipv4(dst_mac, dst_ip, IP_PROTO_ICMP, &icmp)?;
        }
        SocketKind::Tcp => return Err(KernelError::InvalidArgument),
    }
    Ok(data.len())
}

/// Blocks (bounded spin on the NIC RX queue) until a datagram or TCP chunk arrives.
pub fn socket_recv_from(id: u32, out: &mut [u8]) -> Result<(usize, [u8; 4], u16), KernelError> {
    let is_tcp = SOCKETS
        .lock_irqsave()
        .iter()
        .find(|s| s.id == id)
        .ok_or(KernelError::BadHandle)?
        .kind
        == SocketKind::Tcp;
    if is_tcp {
        let (rip, rport) = SOCKETS
            .lock_irqsave()
            .iter()
            .find(|s| s.id == id)
            .map(|s| (s.tcp.remote_ip, s.tcp.remote_port))
            .ok_or(KernelError::BadHandle)?;
        let n = socket_stream_read(id, out)?;
        return Ok((n, rip, rport));
    }

    for _ in 0..RECV_SPIN_LIMIT {
        poll();
        {
            let mut socks = SOCKETS.lock_irqsave();
            let s = socks
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or(KernelError::BadHandle)?;
            if let Some(d) = s.queue.pop_front() {
                let n = d.data.len().min(out.len());
                out[..n].copy_from_slice(&d.data[..n]);
                return Ok((n, d.ip, d.port));
            }
        }
        core::hint::spin_loop();
    }
    Err(KernelError::WouldBlock)
}

/// Neutral kernel object wrapping a datagram or TCP stream socket id.
pub struct SocketObject {
    id: u32,
}

impl SocketObject {
    pub fn open(kind: SocketKind) -> Result<Self, KernelError> {
        Ok(Self {
            id: socket_open(kind)?,
        })
    }
}

impl Drop for SocketObject {
    fn drop(&mut self) {
        socket_close(self.id);
    }
}

impl KernelObject for SocketObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Socket
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        socket_stream_read(self.id, buf)
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        socket_stream_write(self.id, buf)
    }

    fn bind_port(&self, port: u16) -> Result<(), KernelError> {
        socket_bind(self.id, port)
    }

    fn connect_remote(&self, ip: [u8; 4], port: u16) -> Result<(), KernelError> {
        socket_connect(self.id, ip, port)
    }

    fn listen_stream(&self, backlog: usize) -> Result<(), KernelError> {
        socket_listen(self.id, backlog)
    }

    fn accept_stream(
        &self,
        nonblock: bool,
    ) -> Result<(Arc<dyn KernelObject>, [u8; 4], u16), KernelError> {
        let (child_obj, rip, rport) = socket_accept(self.id, nonblock)?;
        Ok((Arc::new(child_obj), rip, rport))
    }

    fn send_to(&self, ip: [u8; 4], port: u16, data: &[u8]) -> Result<usize, KernelError> {
        socket_send_to(self.id, ip, port, data)
    }

    fn recv_from(&self, buf: &mut [u8]) -> Result<(usize, [u8; 4], u16), KernelError> {
        socket_recv_from(self.id, buf)
    }

    fn local_addr(&self) -> Result<([u8; 4], u16), KernelError> {
        socket_local_addr(self.id)
    }

    fn peer_addr(&self) -> Result<([u8; 4], u16), KernelError> {
        socket_peer_addr(self.id)
    }

    fn shutdown(&self, how: u8) -> Result<(), KernelError> {
        socket_shutdown(self.id, how)
    }

    fn poll_status(&self) -> (bool, bool) {
        (socket_has_data(self.id), true)
    }
}

/// Kernel-side ICMP echo round trip (used by the boot self-test).
pub fn ping(target_ip: [u8; 4], seq: u16) -> Result<usize, KernelError> {
    let sock = SocketObject::open(SocketKind::Icmp)?;
    let mut msg = [0u8; 24];
    msg[0] = ICMP_TYPE_ECHO_REQUEST;
    put_be_u16(&mut msg, 6, seq);
    msg[8..24].copy_from_slice(b"roket-icmp-ping!");
    sock.send_to(target_ip, 0, &msg)?;

    let mut reply = [0u8; 64];
    let (n, ip, _) = sock.recv_from(&mut reply)?;
    if ip == target_ip && n >= 8 && reply[0] == ICMP_TYPE_ECHO_REPLY && be_u16(&reply, 6) == seq {
        Ok(n)
    } else {
        Err(KernelError::IoError)
    }
}

/// Kernel-side DNS `A` query round trip against `server` (used by the boot self-test).
pub fn dns_probe(server: [u8; 4]) -> Result<usize, KernelError> {
    let sock = SocketObject::open(SocketKind::Udp)?;
    sock.bind_port(0)?;
    let query: [u8; 29] = [
        0x52, 0x4B, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 7, b'e', b'x',
        b'a', b'm', b'p', b'l', b'e', 3, b'c', b'o', b'm', 0, 0x00, 0x01, 0x00, 0x01,
    ];
    sock.send_to(server, 53, &query)?;
    let mut reply = [0u8; 512];
    let (n, ip, port) = sock.recv_from(&mut reply)?;
    if ip == server && port == 53 && n >= 12 && reply[0] == 0x52 && reply[1] == 0x4B {
        Ok(n)
    } else {
        Err(KernelError::IoError)
    }
}

/// Kernel-side TCP HTTP GET round trip against `server:port` (used by the boot self-test).
pub fn tcp_http_probe(server: [u8; 4], port: u16) -> Result<usize, KernelError> {
    let sock = SocketObject::open(SocketKind::Tcp)?;
    sock.connect_remote(server, port)?;
    sock.write(b"GET / HTTP/1.0\r\nHost: roket\r\n\r\n")?;
    let mut buf = [0u8; 256];
    let n = sock.read(&mut buf)?;
    if n >= 12 && &buf[..8] == b"HTTP/1.0" {
        Ok(n)
    } else {
        Err(KernelError::IoError)
    }
}
