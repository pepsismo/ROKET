use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::mem::size_of;
use core::ptr;
use core::sync::atomic::{AtomicU64, Ordering, fence};

use crate::arch::x86_64::idt;
use crate::drivers::pci;
use crate::error::KernelError;
use crate::mm::paging::{self, PageFlags};
use crate::mm::{PAGE_MASK, PAGE_SIZE, PhysAddr, VirtAddr, frame, phys_to_virt};
use crate::object::{KernelObject, ObjectKind};
use crate::sync::spinlock::SpinLock;

const XHCI_MMIO_BASE: u64 = 0xFFFF_A700_0000_0000;
static NEXT_XHCI_MMIO_VIRT: AtomicU64 = AtomicU64::new(XHCI_MMIO_BASE);

const RING_TRBS: usize = 64;
const MAX_SLOTS: usize = 32;
const MAX_EVENT_QUEUE: usize = 128;
const SPIN_LIMIT: usize = 10_000_000;

// Capability registers
const CAP_CAPLENGTH: usize = 0x00;
const CAP_HCSPARAMS1: usize = 0x04;
const CAP_HCCPARAMS1: usize = 0x10;
const CAP_DBOFF: usize = 0x14;
const CAP_RTSOFF: usize = 0x18;

// Operational registers (offset from op_base)
const OP_USBCMD: usize = 0x00;
const OP_USBSTS: usize = 0x04;
const OP_CRCR: usize = 0x18;
const OP_DCBAAP: usize = 0x30;
const OP_CONFIG: usize = 0x38;
const OP_PORTSC_BASE: usize = 0x400;
const OP_PORT_STRIDE: usize = 0x10;

const USBCMD_RS: u32 = 1 << 0;
const USBCMD_HCRST: u32 = 1 << 1;
const USBSTS_HCH: u32 = 1 << 0;
const USBSTS_CNR: u32 = 1 << 11;

const PORTSC_CCS: u32 = 1 << 0;
const PORTSC_PED: u32 = 1 << 1;
const PORTSC_PR: u32 = 1 << 4;
const PORTSC_PRC: u32 = 1 << 21;
const PORTSC_W1C_MASK: u32 =
    (1 << 17) | (1 << 18) | (1 << 19) | (1 << 20) | (1 << 21) | (1 << 22) | (1 << 23);

// Runtime Interrupter 0 offsets (from rt_base + 0x20)
const IR0_IMAN: usize = 0x20;
const IR0_ERSTSZ: usize = 0x28;
const IR0_ERSTBA: usize = 0x30;
const IR0_ERDP: usize = 0x38;

// TRB types
const TRB_NORMAL: u32 = 1;
const TRB_SETUP_STAGE: u32 = 2;
const TRB_DATA_STAGE: u32 = 3;
const TRB_STATUS_STAGE: u32 = 4;
const TRB_LINK: u32 = 6;
const TRB_ENABLE_SLOT: u32 = 9;
const TRB_ADDRESS_DEVICE: u32 = 11;
const TRB_CONFIGURE_ENDPOINT: u32 = 12;
const TRB_TRANSFER_EVENT: u32 = 32;
const TRB_CMD_COMPLETION: u32 = 33;

const TRB_CYCLE: u32 = 1 << 0;
const TRB_TC: u32 = 1 << 1;
const TRB_IOC: u32 = 1 << 5;
const TRB_IDT: u32 = 1 << 6;
const TRB_DIR_IN: u32 = 1 << 16;

const CC_SUCCESS: u8 = 1;
const CC_SHORT_PACKET: u8 = 13;

// Linux input event types / buttons
const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_REL: u16 = 2;
const SYN_REPORT: u16 = 0;
const REL_X: u16 = 0;
const REL_Y: u16 = 1;
const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Trb {
    param: u64,
    status: u32,
    control: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ErstEntry {
    ring_base: u64,
    ring_size: u32,
    rsv: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct UsbSetupPacket {
    bm_request_type: u8,
    b_request: u8,
    w_value: u16,
    w_index: u16,
    w_length: u16,
}

const _: () = assert!(size_of::<Trb>() == 16);
const _: () = assert!(size_of::<ErstEntry>() == 16);
const _: () = assert!(size_of::<UsbSetupPacket>() == 8);

#[derive(Debug, Clone, Copy)]
pub struct XhciInfo {
    pub pci_device: u8,
    pub ports: u8,
    pub devices: usize,
    pub hid_devices: usize,
    pub keyboards: usize,
    pub mice: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HidKind {
    Keyboard,
    Mouse,
}

#[derive(Clone, Copy)]
struct EvRecord {
    ev_type: u16,
    ev_code: u16,
    ev_val: i32,
    ts_ns: u64,
}

struct Ring {
    phys: PhysAddr,
    virt: *mut Trb,
    enqueue: usize,
    cycle: u32,
}

// SAFETY: `Ring` is exclusively accessed while holding the `XHCI` spinlock.
unsafe impl Send for Ring {}

impl Ring {
    fn alloc() -> Result<Self, KernelError> {
        let phys = frame::alloc_zeroed_frame()?;
        let va = phys_to_virt(phys).map_err(|_| KernelError::BadAddress)?;
        Ok(Self {
            phys,
            virt: va.as_u64() as *mut Trb,
            enqueue: 0,
            cycle: 1,
        })
    }

    fn push(&mut self, param: u64, status: u32, control_no_cycle: u32) -> u64 {
        if self.enqueue == RING_TRBS - 1 {
            // SAFETY: `self.virt` points to a 4 KiB DMA frame holding `RING_TRBS` TRBs.
            unsafe {
                ptr::write_volatile(
                    self.virt.add(RING_TRBS - 1),
                    Trb {
                        param: self.phys.as_u64(),
                        status: 0,
                        control: (TRB_LINK << 10) | TRB_TC | self.cycle,
                    },
                );
            }
            self.enqueue = 0;
            self.cycle ^= 1;
        }
        let idx = self.enqueue;
        // SAFETY: `idx < RING_TRBS - 1` inside owned DMA ring frame.
        unsafe {
            ptr::write_volatile(
                self.virt.add(idx),
                Trb {
                    param,
                    status,
                    control: (control_no_cycle & !TRB_CYCLE) | self.cycle,
                },
            );
        }
        self.enqueue += 1;
        self.phys.as_u64() + (idx * size_of::<Trb>()) as u64
    }
}

struct HidDevice {
    kind: HidKind,
    slot_id: u8,
    ep_dci: u8,
    max_packet: u16,
    int_ring: Ring,
    report_phys: PhysAddr,
    report_virt: *mut u8,
    prev_report: [u8; 8],
    pending: VecDeque<EvRecord>,
}

// SAFETY: `HidDevice` is only accessed while holding the `XHCI` spinlock.
unsafe impl Send for HidDevice {}

struct XhciController {
    rt_base: usize,
    db_base: usize,
    cmd_ring: Ring,
    ev_ring_phys: PhysAddr,
    ev_ring_virt: *const Trb,
    ev_dequeue: usize,
    ev_cycle: u32,
    dcbaa_virt: *mut u64,
    hid_devs: Vec<HidDevice>,
}

// SAFETY: `XhciController` is only accessed while holding the `XHCI` spinlock.
unsafe impl Send for XhciController {}

static XHCI: SpinLock<Option<XhciController>> = SpinLock::new(None);

fn map_mmio(phys: u64, len: u64) -> Result<usize, KernelError> {
    let page_phys = phys & !PAGE_MASK;
    let offset = phys - page_phys;
    let total = offset
        .checked_add(len.max(1))
        .ok_or(KernelError::BadAddress)?;
    let pages = ((total + PAGE_MASK) & !PAGE_MASK) / PAGE_SIZE as u64;
    let virt_base = NEXT_XHCI_MMIO_VIRT.fetch_add(pages * PAGE_SIZE as u64, Ordering::Relaxed);
    let flags = PageFlags::PRESENT
        | PageFlags::WRITABLE
        | PageFlags::WRITE_THROUGH
        | PageFlags::NO_CACHE
        | PageFlags::NO_EXECUTE;
    for i in 0..pages {
        paging::map_page(
            VirtAddr(virt_base + i * PAGE_SIZE as u64),
            PhysAddr(page_phys + i * PAGE_SIZE as u64),
            flags,
        )
        .map_err(|_| KernelError::IoError)?;
    }
    Ok((virt_base + offset) as usize)
}

#[inline]
fn mmio_read32(base: usize, off: usize) -> u32 {
    // SAFETY: Caller guarantees `base + off` lies inside mapped xHCI MMIO.
    unsafe { ptr::read_volatile((base + off) as *const u32) }
}

#[inline]
fn mmio_write32(base: usize, off: usize, val: u32) {
    // SAFETY: Caller guarantees `base + off` lies inside mapped xHCI MMIO.
    unsafe { ptr::write_volatile((base + off) as *mut u32, val) }
}

#[inline]
fn mmio_write64(base: usize, off: usize, val: u64) {
    mmio_write32(base, off, (val & 0xFFFF_FFFF) as u32);
    mmio_write32(base, off + 4, (val >> 32) as u32);
}

fn hid_usage_to_evdev(usage: u8) -> u16 {
    match usage {
        0x04 => 30, // A
        0x05 => 48, // B
        0x06 => 46, // C
        0x07 => 32, // D
        0x08 => 18, // E
        0x09 => 33, // F
        0x0A => 34, // G
        0x0B => 35, // H
        0x0C => 23, // I
        0x0D => 36, // J
        0x0E => 37, // K
        0x0F => 38, // L
        0x10 => 50, // M
        0x11 => 49, // N
        0x12 => 24, // O
        0x13 => 25, // P
        0x14 => 16, // Q
        0x15 => 19, // R
        0x16 => 31, // S
        0x17 => 20, // T
        0x18 => 22, // U
        0x19 => 47, // V
        0x1A => 17, // W
        0x1B => 45, // X
        0x1C => 21, // Y
        0x1D => 44, // Z
        0x1E..=0x26 => 2 + u16::from(usage - 0x1E), // 1..9
        0x27 => 11, // 0
        0x28 => 28, // Enter
        0x29 => 1,  // Esc
        0x2A => 14, // Backspace
        0x2B => 15, // Tab
        0x2C => 57, // Space
        0x2D => 12, // -
        0x2E => 13, // =
        0x36 => 51, // ,
        0x37 => 52, // .
        0x38 => 53, // /
        0x4F => 106, // Right
        0x50 => 105, // Left
        0x51 => 108, // Down
        0x52 => 103, // Up
        _ => 0,
    }
}

impl XhciController {
    fn ring_doorbell(&self, slot: u8, target: u32) {
        fence(Ordering::SeqCst);
        mmio_write32(self.db_base, usize::from(slot) * 4, target);
    }

    fn update_erdp(&self) {
        let erdp = self.ev_ring_phys.as_u64() + (self.ev_dequeue * size_of::<Trb>()) as u64;
        mmio_write64(self.rt_base, IR0_ERDP, erdp | (1 << 3));
    }

    fn poll_event_trb(&mut self) -> Option<Trb> {
        // SAFETY: `ev_ring_virt` points to a mapped 4 KiB Event Ring frame.
        let trb = unsafe { ptr::read_volatile(self.ev_ring_virt.add(self.ev_dequeue)) };
        let cycle = trb.control & TRB_CYCLE;
        if cycle != self.ev_cycle {
            return None;
        }
        self.ev_dequeue += 1;
        if self.ev_dequeue >= RING_TRBS {
            self.ev_dequeue = 0;
            self.ev_cycle ^= 1;
        }
        self.update_erdp();
        Some(trb)
    }

    fn handle_transfer_event(&mut self, trb: Trb) {
        let slot_id = ((trb.control >> 24) & 0xFF) as u8;
        let ep_dci = ((trb.control >> 16) & 0x1F) as u8;
        let cc = ((trb.status >> 24) & 0xFF) as u8;
        if cc != CC_SUCCESS && cc != CC_SHORT_PACKET {
            return;
        }
        let ts = idt::timer_ticks().saturating_mul(10_000_000);
        let Some(dev) = self
            .hid_devs
            .iter_mut()
            .find(|d| d.slot_id == slot_id && d.ep_dci == ep_dci)
        else {
            return;
        };

        let mut report = [0u8; 8];
        // SAFETY: `report_virt` points to an owned 4 KiB DMA buffer.
        unsafe {
            ptr::copy_nonoverlapping(dev.report_virt, report.as_mut_ptr(), 8);
        }

        match dev.kind {
            HidKind::Keyboard => {
                // Modifier byte
                let mods = [
                    (0x01u8, 29u16),  // LCtrl
                    (0x02u8, 42u16),  // LShift
                    (0x04u8, 56u16),  // LAlt
                    (0x10u8, 97u16),  // RCtrl
                    (0x20u8, 54u16),  // RShift
                    (0x40u8, 100u16), // RAlt
                ];
                let old_m = dev.prev_report[0];
                let new_m = report[0];
                for (bit, code) in mods {
                    if (old_m & bit) != (new_m & bit) && dev.pending.len() < MAX_EVENT_QUEUE {
                        dev.pending.push_back(EvRecord {
                            ev_type: EV_KEY,
                            ev_code: code,
                            ev_val: i32::from((new_m & bit) != 0),
                            ts_ns: ts,
                        });
                    }
                }
                // Released keys
                for &old_k in &dev.prev_report[2..8] {
                    if old_k != 0 && !report[2..8].contains(&old_k) {
                        let code = hid_usage_to_evdev(old_k);
                        if code != 0 && dev.pending.len() < MAX_EVENT_QUEUE {
                            dev.pending.push_back(EvRecord {
                                ev_type: EV_KEY,
                                ev_code: code,
                                ev_val: 0,
                                ts_ns: ts,
                            });
                        }
                    }
                }
                // Pressed keys
                for &new_k in &report[2..8] {
                    if new_k != 0 && !dev.prev_report[2..8].contains(&new_k) {
                        let code = hid_usage_to_evdev(new_k);
                        if code != 0 && dev.pending.len() < MAX_EVENT_QUEUE {
                            dev.pending.push_back(EvRecord {
                                ev_type: EV_KEY,
                                ev_code: code,
                                ev_val: 1,
                                ts_ns: ts,
                            });
                        }
                    }
                }
                if dev.pending.len() < MAX_EVENT_QUEUE {
                    dev.pending.push_back(EvRecord {
                        ev_type: EV_SYN,
                        ev_code: SYN_REPORT,
                        ev_val: 0,
                        ts_ns: ts,
                    });
                }
            }
            HidKind::Mouse => {
                let old_b = dev.prev_report[0];
                let new_b = report[0];
                let btns = [(0x01u8, BTN_LEFT), (0x02u8, BTN_RIGHT), (0x04u8, BTN_MIDDLE)];
                for (bit, code) in btns {
                    if (old_b & bit) != (new_b & bit) && dev.pending.len() < MAX_EVENT_QUEUE {
                        dev.pending.push_back(EvRecord {
                            ev_type: EV_KEY,
                            ev_code: code,
                            ev_val: i32::from((new_b & bit) != 0),
                            ts_ns: ts,
                        });
                    }
                }
                let dx = report[1] as i8 as i32;
                let dy = report[2] as i8 as i32;
                if dx != 0 && dev.pending.len() < MAX_EVENT_QUEUE {
                    dev.pending.push_back(EvRecord {
                        ev_type: EV_REL,
                        ev_code: REL_X,
                        ev_val: dx,
                        ts_ns: ts,
                    });
                }
                if dy != 0 && dev.pending.len() < MAX_EVENT_QUEUE {
                    dev.pending.push_back(EvRecord {
                        ev_type: EV_REL,
                        ev_code: REL_Y,
                        ev_val: dy,
                        ts_ns: ts,
                    });
                }
                if dev.pending.len() < MAX_EVENT_QUEUE {
                    dev.pending.push_back(EvRecord {
                        ev_type: EV_SYN,
                        ev_code: SYN_REPORT,
                        ev_val: 0,
                        ts_ns: ts,
                    });
                }
            }
        }
        dev.prev_report = report;

        // Re-arm interrupt IN transfer
        let len = u32::from(dev.max_packet.min(8));
        dev.int_ring
            .push(dev.report_phys.as_u64(), len, (TRB_NORMAL << 10) | TRB_IOC);
        let db_slot = dev.slot_id;
        let db_ep = u32::from(dev.ep_dci);
        self.ring_doorbell(db_slot, db_ep);
    }

    fn drain_events(&mut self) {
        for _ in 0..32 {
            let Some(trb) = self.poll_event_trb() else {
                break;
            };
            let trb_type = (trb.control >> 10) & 0x3F;
            if trb_type == TRB_TRANSFER_EVENT {
                self.handle_transfer_event(trb);
            }
        }
    }

    fn send_cmd(&mut self, param: u64, status: u32, trb_type: u32, extra_ctrl: u32) -> Result<Trb, KernelError> {
        let cmd_ptr = self
            .cmd_ring
            .push(param, status, (trb_type << 10) | extra_ctrl);
        self.ring_doorbell(0, 0);

        for _ in 0..SPIN_LIMIT {
            if let Some(ev) = self.poll_event_trb() {
                let ev_type = (ev.control >> 10) & 0x3F;
                if ev_type == TRB_CMD_COMPLETION && ev.param == cmd_ptr {
                    let cc = ((ev.status >> 24) & 0xFF) as u8;
                    if cc == CC_SUCCESS {
                        return Ok(ev);
                    }
                    return Err(KernelError::IoError);
                } else if ev_type == TRB_TRANSFER_EVENT {
                    self.handle_transfer_event(ev);
                }
            }
            core::hint::spin_loop();
        }
        Err(KernelError::TimedOut)
    }

    fn wait_transfer_event(&mut self, slot_id: u8, ep_dci: u8) -> Result<Trb, KernelError> {
        for _ in 0..SPIN_LIMIT {
            if let Some(ev) = self.poll_event_trb() {
                let ev_type = (ev.control >> 10) & 0x3F;
                if ev_type == TRB_TRANSFER_EVENT {
                    let ev_slot = ((ev.control >> 24) & 0xFF) as u8;
                    let ev_ep = ((ev.control >> 16) & 0x1F) as u8;
                    if ev_slot == slot_id && ev_ep == ep_dci {
                        let cc = ((ev.status >> 24) & 0xFF) as u8;
                        if cc == CC_SUCCESS || cc == CC_SHORT_PACKET {
                            return Ok(ev);
                        }
                        return Err(KernelError::IoError);
                    }
                    self.handle_transfer_event(ev);
                }
            }
            core::hint::spin_loop();
        }
        Err(KernelError::TimedOut)
    }

    fn control_transfer(
        &mut self,
        slot_id: u8,
        ep0_ring: &mut Ring,
        setup: UsbSetupPacket,
        data_phys: Option<u64>,
        data_in: bool,
    ) -> Result<(), KernelError> {
        let len = setup.w_length;
        // SAFETY: `UsbSetupPacket` is 8 bytes packed and copied as little-endian u64.
        let setup_u64 = unsafe { ptr::read_unaligned((&setup as *const UsbSetupPacket) as *const u64) };
        let trt = if len == 0 {
            0u32
        } else if data_in {
            3u32
        } else {
            2u32
        };
        ep0_ring.push(
            setup_u64,
            8,
            (TRB_SETUP_STAGE << 10) | TRB_IDT | (trt << 16),
        );
        if len > 0 {
            if let Some(phys) = data_phys {
                let dir = if data_in { TRB_DIR_IN } else { 0 };
                ep0_ring.push(phys, u32::from(len), (TRB_DATA_STAGE << 10) | dir);
            }
        }
        let status_dir = if len > 0 && data_in { 0 } else { TRB_DIR_IN };
        ep0_ring.push(0, 0, (TRB_STATUS_STAGE << 10) | status_dir | TRB_IOC);
        self.ring_doorbell(slot_id, 1); // EP0 DCI = 1
        self.wait_transfer_event(slot_id, 1)?;
        Ok(())
    }
}

fn write_ctx_u32(base: *mut u8, ctx_idx: usize, ctx_size: usize, dword_idx: usize, val: u32) {
    // SAFETY: Caller ensures `base` points to a zeroed 4 KiB DMA context frame and
    // `(ctx_idx * ctx_size + dword_idx * 4) < PAGE_SIZE`.
    unsafe {
        let p = base.add(ctx_idx * ctx_size + dword_idx * 4) as *mut u32;
        ptr::write_volatile(p, val);
    }
}

fn max_packet_for_speed(speed: u32) -> u16 {
    match speed {
        2 => 8,   // Low Speed
        1 | 3 => 64, // Full Speed / High Speed
        4 => 512, // SuperSpeed
        _ => 8,
    }
}

fn parse_hid_config(data: &[u8]) -> Option<(u8, u8, HidKind, u8, u16)> {
    let mut off = 0usize;
    let mut config_val = 1u8;
    let mut cur_iface: Option<(u8, HidKind)> = None;
    while off + 2 <= data.len() {
        let dlen = usize::from(data[off]);
        let dtype = data[off + 1];
        if dlen < 2 || off + dlen > data.len() {
            break;
        }
        match dtype {
            2 if dlen >= 6 => {
                // Configuration descriptor
                config_val = data[off + 5];
            }
            4 if dlen >= 9 => {
                // Interface descriptor
                let iface_num = data[off + 2];
                let class = data[off + 5];
                let subclass = data[off + 6];
                let proto = data[off + 7];
                if class == 3 && subclass == 1 && proto == 1 {
                    cur_iface = Some((iface_num, HidKind::Keyboard));
                } else if class == 3 && subclass == 1 && proto == 2 {
                    cur_iface = Some((iface_num, HidKind::Mouse));
                } else {
                    cur_iface = None;
                }
            }
            5 if dlen >= 7 => {
                // Endpoint descriptor
                if let Some((iface_num, kind)) = cur_iface {
                    let ep_addr = data[off + 2];
                    let attrs = data[off + 3];
                    let mps = u16::from_le_bytes([data[off + 4], data[off + 5]]) & 0x7FF;
                    if (ep_addr & 0x80) != 0 && (attrs & 0x03) == 0x03 && mps > 0 {
                        let ep_num = ep_addr & 0x0F;
                        let ep_dci = ep_num * 2 + 1;
                        return Some((config_val, iface_num, kind, ep_dci, mps));
                    }
                }
            }
            _ => {}
        }
        off += dlen;
    }
    None
}

/// Discovers an xHCI USB 3.x controller (`0C:03:30`) and initializes attached
/// HID boot-protocol keyboards and mice.
pub fn init() -> Result<XhciInfo, KernelError> {
    let devs = pci::find_all_by_class(0x0C, 0x03, Some(0x30));
    let dev = devs.first().copied().ok_or(KernelError::NotFound)?;
    pci::enable_bus_master(dev.addr);

    let bar0 = pci::read_mmio_bar(dev.addr, 0).ok_or(KernelError::IoError)?;
    if bar0 == 0 {
        return Err(KernelError::IoError);
    }
    let cap_base = map_mmio(bar0, 0x10000)?;

    let caplen = (mmio_read32(cap_base, CAP_CAPLENGTH) & 0xFF) as usize;
    let hcsparams1 = mmio_read32(cap_base, CAP_HCSPARAMS1);
    let hccparams1 = mmio_read32(cap_base, CAP_HCCPARAMS1);
    let dboff = (mmio_read32(cap_base, CAP_DBOFF) & !0x3) as usize;
    let rtsoff = (mmio_read32(cap_base, CAP_RTSOFF) & !0x1F) as usize;

    let max_slots = (hcsparams1 & 0xFF) as usize;
    let max_ports = ((hcsparams1 >> 24) & 0xFF) as u8;
    let ctx_size = if (hccparams1 & (1 << 2)) != 0 { 64 } else { 32 };

    let op_base = cap_base + caplen;
    let db_base = cap_base + dboff;
    let rt_base = cap_base + rtsoff;

    // Halt controller
    let cmd = mmio_read32(op_base, OP_USBCMD);
    mmio_write32(op_base, OP_USBCMD, cmd & !USBCMD_RS);
    for _ in 0..1_000_000 {
        if (mmio_read32(op_base, OP_USBSTS) & USBSTS_HCH) != 0 {
            break;
        }
        core::hint::spin_loop();
    }

    // Reset controller
    mmio_write32(op_base, OP_USBCMD, USBCMD_HCRST);
    for _ in 0..2_000_000 {
        let c = mmio_read32(op_base, OP_USBCMD);
        let s = mmio_read32(op_base, OP_USBSTS);
        if (c & USBCMD_HCRST) == 0 && (s & USBSTS_CNR) == 0 {
            break;
        }
        core::hint::spin_loop();
    }

    let enabled_slots = max_slots.min(MAX_SLOTS);
    mmio_write32(op_base, OP_CONFIG, enabled_slots as u32);

    let dcbaa_phys = frame::alloc_zeroed_frame()?;
    let dcbaa_virt = phys_to_virt(dcbaa_phys).map_err(|_| KernelError::BadAddress)?.as_u64() as *mut u64;
    mmio_write64(op_base, OP_DCBAAP, dcbaa_phys.as_u64());

    let cmd_ring = Ring::alloc()?;
    mmio_write64(op_base, OP_CRCR, cmd_ring.phys.as_u64() | 1);

    let ev_ring_phys = frame::alloc_zeroed_frame()?;
    let ev_ring_virt = phys_to_virt(ev_ring_phys).map_err(|_| KernelError::BadAddress)?.as_u64() as *const Trb;

    let erst_phys = frame::alloc_zeroed_frame()?;
    let erst_virt = phys_to_virt(erst_phys).map_err(|_| KernelError::BadAddress)?.as_u64() as *mut ErstEntry;
    // SAFETY: `erst_virt` points to a zeroed 4 KiB DMA page.
    unsafe {
        ptr::write_volatile(
            erst_virt,
            ErstEntry {
                ring_base: ev_ring_phys.as_u64(),
                ring_size: RING_TRBS as u32,
                rsv: 0,
            },
        );
    }

    mmio_write32(rt_base, IR0_IMAN, 0);
    mmio_write32(rt_base, IR0_ERSTSZ, 1);
    mmio_write64(rt_base, IR0_ERDP, ev_ring_phys.as_u64());
    mmio_write64(rt_base, IR0_ERSTBA, erst_phys.as_u64());

    // Start controller
    mmio_write32(op_base, OP_USBCMD, USBCMD_RS);
    for _ in 0..1_000_000 {
        if (mmio_read32(op_base, OP_USBSTS) & USBSTS_HCH) == 0 {
            break;
        }
        core::hint::spin_loop();
    }

    let mut ctrl = XhciController {
        rt_base,
        db_base,
        cmd_ring,
        ev_ring_phys,
        ev_ring_virt,
        ev_dequeue: 0,
        ev_cycle: 1,
        dcbaa_virt,
        hid_devs: Vec::new(),
    };

    let mut usb_devices = 0usize;
    let mut keyboards = 0usize;
    let mut mice = 0usize;

    for port in 1..=max_ports {
        let port_off = OP_PORTSC_BASE + usize::from(port - 1) * OP_PORT_STRIDE;
        let portsc = mmio_read32(op_base, port_off);
        if (portsc & PORTSC_CCS) == 0 {
            continue;
        }

        // Reset port if not enabled
        if (portsc & PORTSC_PED) == 0 {
            mmio_write32(op_base, port_off, (portsc & !PORTSC_W1C_MASK) | PORTSC_PR);
            for _ in 0..2_000_000 {
                let s = mmio_read32(op_base, port_off);
                if (s & PORTSC_PRC) != 0 || (s & PORTSC_PED) != 0 {
                    mmio_write32(op_base, port_off, (s & !PORTSC_W1C_MASK) | PORTSC_PRC);
                    break;
                }
                core::hint::spin_loop();
            }
        }
        let portsc = mmio_read32(op_base, port_off);
        if (portsc & PORTSC_PED) == 0 {
            continue;
        }
        let speed = (portsc >> 10) & 0x0F;
        let Ok(ev) = ctrl.send_cmd(0, 0, TRB_ENABLE_SLOT, 0) else {
            continue;
        };
        let slot_id = ((ev.control >> 24) & 0xFF) as u8;
        if slot_id == 0 || usize::from(slot_id) > enabled_slots {
            continue;
        }

        let Ok(dev_ctx_phys) = frame::alloc_zeroed_frame() else {
            continue;
        };
        let Ok(in_ctx_phys) = frame::alloc_zeroed_frame() else {
            continue;
        };
        let Ok(in_ctx_va) = phys_to_virt(in_ctx_phys) else {
            continue;
        };
        let Ok(mut ep0_ring) = Ring::alloc() else {
            continue;
        };
        let Ok(dma_phys) = frame::alloc_zeroed_frame() else {
            continue;
        };
        let Ok(dma_va) = phys_to_virt(dma_phys) else {
            continue;
        };
        let in_ctx = in_ctx_va.as_u64() as *mut u8;
        let dma_ptr = dma_va.as_u64() as *mut u8;

        // SAFETY: `slot_id <= enabled_slots < 512` inside 4 KiB DCBAA frame.
        unsafe {
            ptr::write_volatile(ctrl.dcbaa_virt.add(usize::from(slot_id)), dev_ctx_phys.as_u64());
        }

        // Input Control Context (ctx 0): Add Slot (bit 0) + Add EP0 (bit 1)
        write_ctx_u32(in_ctx, 0, ctx_size, 1, 0b11);
        // Slot Context (ctx 1)
        write_ctx_u32(in_ctx, 1, ctx_size, 0, (1 << 27) | (speed << 20));
        write_ctx_u32(in_ctx, 1, ctx_size, 1, u32::from(port) << 16);
        // EP0 Context (ctx 2)
        let mps0 = u32::from(max_packet_for_speed(speed));
        write_ctx_u32(in_ctx, 2, ctx_size, 1, (3 << 1) | (4 << 3) | (mps0 << 16));
        let ep0_dq = ep0_ring.phys.as_u64() | 1;
        write_ctx_u32(in_ctx, 2, ctx_size, 2, (ep0_dq & 0xFFFF_FFFF) as u32);
        write_ctx_u32(in_ctx, 2, ctx_size, 3, (ep0_dq >> 32) as u32);
        write_ctx_u32(in_ctx, 2, ctx_size, 4, 8);

        if ctrl
            .send_cmd(
                in_ctx_phys.as_u64(),
                0,
                TRB_ADDRESS_DEVICE,
                u32::from(slot_id) << 24,
            )
            .is_err()
        {
            continue;
        }
        usb_devices += 1;

        // GET_DESCRIPTOR(DEVICE, 18)
        let get_dev = UsbSetupPacket {
            bm_request_type: 0x80,
            b_request: 6,
            w_value: 0x0100,
            w_index: 0,
            w_length: 18,
        };
        if ctrl
            .control_transfer(slot_id, &mut ep0_ring, get_dev, Some(dma_phys.as_u64()), true)
            .is_err()
        {
            continue;
        }

        // GET_DESCRIPTOR(CONFIG, 9) to read wTotalLength
        let get_cfg_hdr = UsbSetupPacket {
            bm_request_type: 0x80,
            b_request: 6,
            w_value: 0x0200,
            w_index: 0,
            w_length: 9,
        };
        if ctrl
            .control_transfer(slot_id, &mut ep0_ring, get_cfg_hdr, Some(dma_phys.as_u64()), true)
            .is_err()
        {
            continue;
        }
        // SAFETY: `dma_ptr` holds the 9-byte configuration descriptor header.
        let total_len = unsafe {
            let lo = ptr::read_volatile(dma_ptr.add(2));
            let hi = ptr::read_volatile(dma_ptr.add(3));
            u16::from_le_bytes([lo, hi]).min(512)
        };
        if total_len < 9 {
            continue;
        }
        let get_cfg = UsbSetupPacket {
            bm_request_type: 0x80,
            b_request: 6,
            w_value: 0x0200,
            w_index: 0,
            w_length: total_len,
        };
        if ctrl
            .control_transfer(slot_id, &mut ep0_ring, get_cfg, Some(dma_phys.as_u64()), true)
            .is_err()
        {
            continue;
        }
        // SAFETY: `dma_ptr` holds `total_len <= 512` bytes inside owned DMA page.
        let cfg_slice = unsafe { core::slice::from_raw_parts(dma_ptr, usize::from(total_len)) };
        let Some((cfg_val, iface_num, kind, ep_dci, mps)) = parse_hid_config(cfg_slice) else {
            continue;
        };

        // SET_CONFIGURATION
        let set_cfg = UsbSetupPacket {
            bm_request_type: 0x00,
            b_request: 9,
            w_value: u16::from(cfg_val),
            w_index: 0,
            w_length: 0,
        };
        let _ = ctrl.control_transfer(slot_id, &mut ep0_ring, set_cfg, None, false);

        // SET_PROTOCOL (0 = Boot Protocol)
        let set_proto = UsbSetupPacket {
            bm_request_type: 0x21,
            b_request: 0x0B,
            w_value: 0,
            w_index: u16::from(iface_num),
            w_length: 0,
        };
        let _ = ctrl.control_transfer(slot_id, &mut ep0_ring, set_proto, None, false);

        // Configure Interrupt IN Endpoint
        let Ok(mut int_ring) = Ring::alloc() else {
            continue;
        };
        let Ok(report_phys) = frame::alloc_zeroed_frame() else {
            continue;
        };
        let Ok(report_va) = phys_to_virt(report_phys) else {
            continue;
        };

        // SAFETY: Zeroing 4 KiB input context before Configure Endpoint command.
        unsafe {
            ptr::write_bytes(in_ctx, 0, PAGE_SIZE);
        }
        write_ctx_u32(in_ctx, 0, ctx_size, 1, (1u32 << 0) | (1u32 << ep_dci));
        write_ctx_u32(
            in_ctx,
            1,
            ctx_size,
            0,
            (u32::from(ep_dci) << 27) | (speed << 20),
        );
        write_ctx_u32(in_ctx, 1, ctx_size, 1, u32::from(port) << 16);
        let ep_ctx_idx = usize::from(ep_dci) + 1;
        // ep_type = 7 (Interrupt IN), cerr = 3, interval = 4
        write_ctx_u32(
            in_ctx,
            ep_ctx_idx,
            ctx_size,
            0,
            4 << 16,
        );
        write_ctx_u32(
            in_ctx,
            ep_ctx_idx,
            ctx_size,
            1,
            (3 << 1) | (7 << 3) | (u32::from(mps) << 16),
        );
        let int_dq = int_ring.phys.as_u64() | 1;
        write_ctx_u32(in_ctx, ep_ctx_idx, ctx_size, 2, (int_dq & 0xFFFF_FFFF) as u32);
        write_ctx_u32(in_ctx, ep_ctx_idx, ctx_size, 3, (int_dq >> 32) as u32);
        write_ctx_u32(in_ctx, ep_ctx_idx, ctx_size, 4, u32::from(mps) | (u32::from(mps) << 16));

        if ctrl
            .send_cmd(
                in_ctx_phys.as_u64(),
                0,
                TRB_CONFIGURE_ENDPOINT,
                u32::from(slot_id) << 24,
            )
            .is_err()
        {
            continue;
        }

        // Queue initial Interrupt IN Normal TRB
        int_ring.push(
            report_phys.as_u64(),
            u32::from(mps.min(8)),
            (TRB_NORMAL << 10) | TRB_IOC,
        );
        ctrl.ring_doorbell(slot_id, u32::from(ep_dci));

        match kind {
            HidKind::Keyboard => keyboards += 1,
            HidKind::Mouse => mice += 1,
        }
        ctrl.hid_devs.push(HidDevice {
            kind,
            slot_id,
            ep_dci,
            max_packet: mps,
            int_ring,
            report_phys,
            report_virt: report_va.as_u64() as *mut u8,
            prev_report: [0; 8],
            pending: VecDeque::new(),
        });
    }

    let info = XhciInfo {
        pci_device: dev.addr.device,
        ports: max_ports,
        devices: usb_devices,
        hid_devices: ctrl.hid_devs.len(),
        keyboards,
        mice,
    };
    *XHCI.lock_irqsave() = Some(ctrl);
    Ok(info)
}

pub fn hid_device_count() -> usize {
    XHCI.lock_irqsave()
        .as_ref()
        .map_or(0, |c| c.hid_devs.len())
}

pub struct XhciInputNode {
    index: usize,
}

impl XhciInputNode {
    pub const fn new(index: usize) -> Self {
        Self { index }
    }
}

impl KernelObject for XhciInputNode {
    fn kind(&self) -> ObjectKind {
        ObjectKind::File
    }

    fn poll_status(&self) -> (bool, bool) {
        let mut guard = XHCI.lock_irqsave();
        if let Some(ctrl) = guard.as_mut() {
            ctrl.drain_events();
            if let Some(dev) = ctrl.hid_devs.get(self.index) {
                return (!dev.pending.is_empty(), true);
            }
        }
        (false, true)
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        self.read_with_mode(buf, false)
    }

    fn read_with_mode(&self, buf: &mut [u8], nonblock: bool) -> Result<usize, KernelError> {
        if buf.len() < 24 {
            return Err(KernelError::InvalidArgument);
        }
        let max_records = buf.len() / 24;
        loop {
            let mut written = 0usize;
            {
                let mut guard = XHCI.lock_irqsave();
                if let Some(ctrl) = guard.as_mut() {
                    ctrl.drain_events();
                    if let Some(dev) = ctrl.hid_devs.get_mut(self.index) {
                        for idx in 0..max_records {
                            let Some(ev) = dev.pending.pop_front() else {
                                break;
                            };
                            let sec = (ev.ts_ns / 1_000_000_000) as i64;
                            let usec = ((ev.ts_ns % 1_000_000_000) / 1_000) as i64;
                            let dst = &mut buf[idx * 24..(idx + 1) * 24];
                            dst[0..8].copy_from_slice(&sec.to_le_bytes());
                            dst[8..16].copy_from_slice(&usec.to_le_bytes());
                            dst[16..18].copy_from_slice(&ev.ev_type.to_le_bytes());
                            dst[18..20].copy_from_slice(&ev.ev_code.to_le_bytes());
                            dst[20..24].copy_from_slice(&ev.ev_val.to_le_bytes());
                            written += 24;
                        }
                    }
                }
            }
            if written > 0 {
                return Ok(written);
            }
            if nonblock {
                return Err(KernelError::WouldBlock);
            }
            crate::task::yield_now();
        }
    }

    fn write(&self, _buf: &[u8]) -> Result<usize, KernelError> {
        Err(KernelError::NotSupported)
    }

    fn input_device_info(&self) -> Option<(alloc::string::String, bool)> {
        let guard = XHCI.lock_irqsave();
        let dev = guard.as_ref()?.hid_devs.get(self.index)?;
        match dev.kind {
            HidKind::Keyboard => Some((alloc::string::String::from("USB HID Keyboard"), true)),
            HidKind::Mouse => Some((alloc::string::String::from("USB HID Mouse"), false)),
        }
    }
}
