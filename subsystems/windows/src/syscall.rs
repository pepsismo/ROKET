use core::mem::{offset_of, size_of};

use crate::ntstatus::{
    STATUS_ACCESS_VIOLATION, STATUS_END_OF_FILE, STATUS_INVALID_HANDLE, STATUS_INVALID_PARAMETER,
    STATUS_NOT_IMPLEMENTED, STATUS_SUCCESS, from_host_error,
};
use crate::{HostError, MapPerms, SeekWhence, SocketKind, SyscallHost};

const SSN_NT_READ_FILE: u64 = 0x0006;
const SSN_NT_WRITE_FILE: u64 = 0x0008;
const SSN_NT_CLOSE: u64 = 0x000F;
const SSN_NT_ALLOCATE_VIRTUAL_MEMORY: u64 = 0x0018;
const SSN_NT_TERMINATE_PROCESS: u64 = 0x002C;
const SSN_NT_OPEN_FILE: u64 = 0x0033;
const SSN_NT_CREATE_FILE: u64 = 0x0055;
const SSN_WIN32K_FILL_RECT: u64 = 0x1001;

// Winsock (`ws2_32.dll`) internal syscalls (see docs/specs/macos-windows-sockets.md).
const SSN_WS_SOCKET: u64 = 0x1010;
const SSN_WS_BIND: u64 = 0x1011;
const SSN_WS_SENDTO: u64 = 0x1012;
const SSN_WS_RECVFROM: u64 = 0x1013;
const SSN_WS_CLOSESOCKET: u64 = 0x1014;
const SSN_WS_CONNECT: u64 = 0x1015;
const SSN_WS_SEND: u64 = 0x1016;
const SSN_WS_RECV: u64 = 0x1017;
const SSN_WS_STARTUP: u64 = 0x1020;
const SSN_WS_CLEANUP: u64 = 0x1021;

// Kernel32 extended services (see docs/specs/windows-kernel32-heap-file-time.md).
const SSN_K32_HEAP_ALLOC: u64 = 0x1030;
const SSN_K32_HEAP_FREE: u64 = 0x1031;
const SSN_K32_SLEEP: u64 = 0x1032;
const SSN_K32_GET_TICK_COUNT64: u64 = 0x1033;
const SSN_K32_CREATE_FILE_A: u64 = 0x1034;
const SSN_K32_READ_FILE: u64 = 0x1035;
const SSN_K32_GET_CURRENT_DIRECTORY_A: u64 = 0x1036;
const SSN_K32_SET_CURRENT_DIRECTORY_A: u64 = 0x1037;
const SSN_K32_CREATE_DIRECTORY_A: u64 = 0x1038;
const SSN_K32_MOVE_FILE_A: u64 = 0x1039;
const SSN_K32_SET_FILE_POINTER: u64 = 0x103A;
const SSN_K32_SET_END_OF_FILE: u64 = 0x103B;
const SSN_K32_DELETE_FILE_A: u64 = 0x103C;

const INVALID_SET_FILE_POINTER: u64 = 0xFFFF_FFFF;

const HEAP_BLOCK_MAGIC: u64 = 0x524F_4B45_5448_5031; // "ROKETHP1"
const INVALID_HANDLE_VALUE: u64 = u64::MAX;

const AF_INET: u32 = 2;
const SOCK_STREAM: u32 = 1;
const SOCK_DGRAM: u32 = 2;
const IPPROTO_ICMP: u32 = 1;
const IPPROTO_TCP: u32 = 6;
const IPPROTO_UDP: u32 = 17;
const SOCKADDR_IN_LEN: usize = 16;
const MAX_DGRAM: usize = 1500;
const INVALID_SOCKET: u64 = u64::MAX;
const SOCKET_ERROR: u64 = u64::MAX; // (int)-1 sign-extended

#[repr(C)]
#[derive(Clone, Copy)]
struct UnicodeString64 {
    length: u16,
    maximum_length: u16,
    _pad: u32,
    buffer: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ObjectAttributes64 {
    length: u32,
    _pad0: u32,
    root_directory: u64,
    object_name: u64,
    attributes: u32,
    _pad1: u32,
    security_descriptor: u64,
    security_qos: u64,
}

const _: () = assert!(size_of::<UnicodeString64>() == 16);
const _: () = assert!(offset_of!(UnicodeString64, buffer) == 8);
const _: () = assert!(size_of::<ObjectAttributes64>() == 48);
const _: () = assert!(offset_of!(ObjectAttributes64, object_name) == 16);

const NT_CURRENT_PROCESS: u64 = u64::MAX; // (HANDLE)-1
const NT_CURRENT_THREAD: u64 = u64::MAX - 1; // (HANDLE)-2

const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;

const PAGE_READONLY: u32 = 0x02;
const PAGE_READWRITE: u32 = 0x04;
const PAGE_EXECUTE_READ: u32 = 0x20;
const PAGE_SIZE: usize = 4096;

const IO_CHUNK_SIZE: usize = 256;

fn read_user_u64(ops: &dyn SyscallHost, addr: u64) -> Result<u64, u32> {
    let mut raw = [0u8; 8];
    ops.copy_from_user(&mut raw, addr).map_err(from_host_error)?;
    Ok(u64::from_le_bytes(raw))
}

fn write_user_u64(ops: &dyn SyscallHost, addr: u64, val: u64) -> Result<(), u32> {
    ops.copy_to_user(addr, &val.to_le_bytes())
        .map_err(from_host_error)
}

/// Translates a Windows `HANDLE` (multiples of 4: `0x4` -> `HandleId(1)`) into
/// a neutral kernel handle index, rejecting pseudo-handles.
fn translate_win_handle(handle: u64) -> Result<u32, u32> {
    if handle == 0 || handle == NT_CURRENT_PROCESS || handle == NT_CURRENT_THREAD {
        return Err(STATUS_INVALID_HANDLE);
    }
    if (handle & 0x3) != 0 {
        return Err(STATUS_INVALID_HANDLE);
    }
    u32::try_from(handle >> 2).map_err(|_| STATUS_INVALID_HANDLE)
}

fn nt_write_file(ops: &dyn SyscallHost, file_handle: u64, user_rsp: u64) -> u32 {
    let kernel_handle = match translate_win_handle(file_handle) {
        Ok(h) => h,
        Err(st) => return st,
    };

    // Win64 syscall stack arguments: [RSP+0x28]=IoStatusBlock, [RSP+0x30]=Buffer, [RSP+0x38]=Length
    let io_status_ptr = match read_user_u64(ops, user_rsp.wrapping_add(0x28)) {
        Ok(v) => v,
        Err(st) => return st,
    };
    let buf_ptr = match read_user_u64(ops, user_rsp.wrapping_add(0x30)) {
        Ok(v) => v,
        Err(st) => return st,
    };
    let len_raw = match read_user_u64(ops, user_rsp.wrapping_add(0x38)) {
        Ok(v) => v as u32 as usize,
        Err(st) => return st,
    };

    let mut total_written: usize = 0;
    let mut chunk = [0u8; IO_CHUNK_SIZE];

    while total_written < len_raw {
        let step = (len_raw - total_written).min(IO_CHUNK_SIZE);
        let Some(src_addr) = buf_ptr.checked_add(total_written as u64) else {
            return STATUS_ACCESS_VIOLATION;
        };
        if let Err(err) = ops.copy_from_user(&mut chunk[..step], src_addr) {
            return from_host_error(err);
        }
        match ops.write_handle(kernel_handle, &chunk[..step]) {
            Ok(0) => break,
            Ok(n) => {
                total_written = total_written.saturating_add(n);
                if n < step {
                    break;
                }
            }
            Err(err) => return from_host_error(err),
        }
    }

    // Write IO_STATUS_BLOCK { Status: u64, Information: u64 } if provided.
    if io_status_ptr != 0 {
        let mut iosb = [0u8; 16];
        iosb[0..4].copy_from_slice(&STATUS_SUCCESS.to_le_bytes());
        iosb[8..16].copy_from_slice(&(total_written as u64).to_le_bytes());
        if let Err(err) = ops.copy_to_user(io_status_ptr, &iosb) {
            return from_host_error(err);
        }
    }

    STATUS_SUCCESS
}

fn nt_close(ops: &dyn SyscallHost, handle: u64) -> u32 {
    let kernel_handle = match translate_win_handle(handle) {
        Ok(h) => h,
        Err(st) => return st,
    };
    match ops.close_handle(kernel_handle) {
        Ok(()) => STATUS_SUCCESS,
        Err(err) => from_host_error(err),
    }
}

fn nt_allocate_virtual_memory(
    ops: &dyn SyscallHost,
    process_handle: u64,
    base_addr_ptr: u64,
    region_size_ptr: u64,
    user_rsp: u64,
) -> u32 {
    if process_handle != NT_CURRENT_PROCESS {
        return STATUS_INVALID_HANDLE;
    }
    if base_addr_ptr == 0 || region_size_ptr == 0 {
        return STATUS_INVALID_PARAMETER;
    }

    let req_base = match read_user_u64(ops, base_addr_ptr) {
        Ok(v) => v,
        Err(st) => return st,
    };
    let req_size = match read_user_u64(ops, region_size_ptr) {
        Ok(v) => v,
        Err(st) => return st,
    };
    let alloc_type = match read_user_u64(ops, user_rsp.wrapping_add(0x28)) {
        Ok(v) => v as u32,
        Err(st) => return st,
    };
    let protect = match read_user_u64(ops, user_rsp.wrapping_add(0x30)) {
        Ok(v) => v as u32,
        Err(st) => return st,
    };

    if req_size == 0 {
        return STATUS_INVALID_PARAMETER;
    }
    let Some(aligned_size_u64) = req_size
        .checked_add((PAGE_SIZE - 1) as u64)
        .map(|v| v & !((PAGE_SIZE - 1) as u64))
    else {
        return STATUS_INVALID_PARAMETER;
    };
    let Ok(aligned_size) = usize::try_from(aligned_size_u64) else {
        return STATUS_INVALID_PARAMETER;
    };

    let perms = match protect {
        PAGE_READONLY => MapPerms {
            read: true,
            write: false,
            exec: false,
        },
        PAGE_READWRITE => MapPerms {
            read: true,
            write: true,
            exec: false,
        },
        PAGE_EXECUTE_READ => MapPerms {
            read: true,
            write: false,
            exec: true,
        },
        _ => return STATUS_INVALID_PARAMETER,
    };

    let want_reserve = (alloc_type & MEM_RESERVE) != 0;
    let want_commit = (alloc_type & MEM_COMMIT) != 0;
    if !want_reserve && !want_commit {
        return STATUS_INVALID_PARAMETER;
    }

    let result_base = if want_reserve {
        let hint = if req_base == 0 { None } else { Some(req_base) };
        match ops.reserve_memory(hint, aligned_size, perms) {
            Ok(addr) => addr,
            Err(err) => return from_host_error(err),
        }
    } else {
        req_base
    };

    if want_commit {
        if let Err(err) = ops.commit_memory(result_base, aligned_size) {
            return from_host_error(err);
        }
    }

    if let Err(st) = write_user_u64(ops, base_addr_ptr, result_base) {
        return st;
    }
    if let Err(st) = write_user_u64(ops, region_size_ptr, aligned_size as u64) {
        return st;
    }

    STATUS_SUCCESS
}

fn nt_read_file(ops: &dyn SyscallHost, file_handle: u64, user_rsp: u64) -> u32 {
    let kernel_handle = match translate_win_handle(file_handle) {
        Ok(h) => h,
        Err(st) => return st,
    };

    let io_status_ptr = match read_user_u64(ops, user_rsp.wrapping_add(0x28)) {
        Ok(v) => v,
        Err(st) => return st,
    };
    let buf_ptr = match read_user_u64(ops, user_rsp.wrapping_add(0x30)) {
        Ok(v) => v,
        Err(st) => return st,
    };
    let len_raw = match read_user_u64(ops, user_rsp.wrapping_add(0x38)) {
        Ok(v) => v as u32 as usize,
        Err(st) => return st,
    };

    let mut total_read: usize = 0;
    let mut chunk = [0u8; IO_CHUNK_SIZE];

    while total_read < len_raw {
        let step = (len_raw - total_read).min(IO_CHUNK_SIZE);
        match ops.read_handle(kernel_handle, &mut chunk[..step]) {
            Ok(0) => break,
            Ok(n) => {
                let Some(dst_addr) = buf_ptr.checked_add(total_read as u64) else {
                    return STATUS_ACCESS_VIOLATION;
                };
                if let Err(err) = ops.copy_to_user(dst_addr, &chunk[..n]) {
                    return from_host_error(err);
                }
                total_read = total_read.saturating_add(n);
                if n < step {
                    break;
                }
            }
            Err(err) => return from_host_error(err),
        }
    }

    let status = if len_raw > 0 && total_read == 0 {
        STATUS_END_OF_FILE
    } else {
        STATUS_SUCCESS
    };

    if io_status_ptr != 0 {
        let mut iosb = [0u8; 16];
        iosb[0..4].copy_from_slice(&status.to_le_bytes());
        iosb[8..16].copy_from_slice(&(total_read as u64).to_le_bytes());
        if let Err(err) = ops.copy_to_user(io_status_ptr, &iosb) {
            return from_host_error(err);
        }
    }

    status
}

fn nt_open_or_create_file(
    ops: &dyn SyscallHost,
    file_handle_out: u64,
    desired_access: u64,
    obj_attr_ptr: u64,
    io_status_ptr: u64,
    create: bool,
) -> u32 {
    if file_handle_out == 0 || obj_attr_ptr == 0 {
        return STATUS_INVALID_PARAMETER;
    }

    let mut oa_raw = [0u8; size_of::<ObjectAttributes64>()];
    if let Err(err) = ops.copy_from_user(&mut oa_raw, obj_attr_ptr) {
        return from_host_error(err);
    }
    let obj_name_ptr = u64::from_le_bytes([
        oa_raw[16], oa_raw[17], oa_raw[18], oa_raw[19], oa_raw[20], oa_raw[21], oa_raw[22],
        oa_raw[23],
    ]);
    if obj_name_ptr == 0 {
        return STATUS_INVALID_PARAMETER;
    }

    let mut us_raw = [0u8; size_of::<UnicodeString64>()];
    if let Err(err) = ops.copy_from_user(&mut us_raw, obj_name_ptr) {
        return from_host_error(err);
    }
    let byte_len = u16::from_le_bytes([us_raw[0], us_raw[1]]) as usize;
    let buf_ptr = u64::from_le_bytes([
        us_raw[8], us_raw[9], us_raw[10], us_raw[11], us_raw[12], us_raw[13], us_raw[14],
        us_raw[15],
    ]);

    if byte_len == 0 || (byte_len & 1) != 0 || byte_len > 512 || buf_ptr == 0 {
        return STATUS_INVALID_PARAMETER;
    }

    let mut utf16_raw = [0u8; 512];
    if let Err(err) = ops.copy_from_user(&mut utf16_raw[..byte_len], buf_ptr) {
        return from_host_error(err);
    }

    // Decode UTF-16LE -> ASCII and normalize `\` -> `/`.
    let mut ascii = [0u8; 256];
    let char_count = byte_len / 2;
    for i in 0..char_count {
        let ch = u16::from_le_bytes([utf16_raw[i * 2], utf16_raw[i * 2 + 1]]);
        if ch == 0 || ch >= 0x80 {
            return STATUS_INVALID_PARAMETER;
        }
        ascii[i] = if ch as u8 == b'\\' { b'/' } else { ch as u8 };
    }

    let Ok(full_str) = core::str::from_utf8(&ascii[..char_count]) else {
        return STATUS_INVALID_PARAMETER;
    };

    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let norm_path = match translate_win_path(full_str, cwd_opt, &mut vfs_buf) {
        Ok(p) => p,
        Err(err) => return from_host_error(err),
    };

    // GENERIC_WRITE (0x40000000) or FILE_WRITE_DATA (0x2)
    let writable = create || (desired_access & 0x4000_0002) != 0;
    let kernel_handle = match ops.open_file(norm_path, create, create, writable) {
        Ok(h) => h,
        Err(err) => return from_host_error(err),
    };
    let win_handle = u64::from(kernel_handle) << 2;
    if let Err(st) = write_user_u64(ops, file_handle_out, win_handle) {
        return st;
    }

    if io_status_ptr != 0 {
        let mut iosb = [0u8; 16];
        iosb[0..4].copy_from_slice(&STATUS_SUCCESS.to_le_bytes());
        iosb[8..16].copy_from_slice(&1u64.to_le_bytes()); // FILE_OPENED = 1
        if let Err(err) = ops.copy_to_user(io_status_ptr, &iosb) {
            return from_host_error(err);
        }
    }

    STATUS_SUCCESS
}

fn win32k_fill_rect(ops: &dyn SyscallHost, rect_ptr: u64, brush: u64) -> u32 {
    if rect_ptr == 0 {
        return 0;
    }
    let mut raw = [0u8; 16];
    if ops.copy_from_user(&mut raw, rect_ptr).is_err() {
        return 0;
    }
    let left = i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
    let top = i32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
    let right = i32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
    let bottom = i32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
    if left < 0 || top < 0 || right <= left || bottom <= top {
        return 0;
    }
    // Win32 COLORREF is 0x00BBGGRR -> convert to 0x00RRGGBB for VirtIO-gpu BGRX.
    let colorref = (brush as u32) & 0x00FF_FFFF;
    let r = colorref & 0xFF;
    let g = (colorref >> 8) & 0xFF;
    let b = (colorref >> 16) & 0xFF;
    let rgb = (r << 16) | (g << 8) | b;
    match ops.draw_rect(
        left as u32,
        top as u32,
        (right - left) as u32,
        (bottom - top) as u32,
        rgb,
    ) {
        Ok(()) => 1,
        Err(_) => 0,
    }
}

fn read_sockaddr_in(ops: &dyn SyscallHost, ptr: u64, len: u64) -> Option<([u8; 4], u16)> {
    if ptr == 0 || (len as u32 as usize) < SOCKADDR_IN_LEN {
        return None;
    }
    let mut raw = [0u8; SOCKADDR_IN_LEN];
    ops.copy_from_user(&mut raw, ptr).ok()?;
    if u16::from_le_bytes([raw[0], raw[1]]) != AF_INET as u16 {
        return None;
    }
    Some(([raw[4], raw[5], raw[6], raw[7]], u16::from_be_bytes([raw[2], raw[3]])))
}

fn ws_handle(s: u64) -> Option<u32> {
    translate_win_handle(s).ok()
}

fn ws_socket(ops: &dyn SyscallHost, af: u64, ty: u64, proto: u64) -> u64 {
    if (af as u32) != AF_INET {
        return INVALID_SOCKET;
    }
    let kind = match (ty as u32, proto as u32) {
        (SOCK_STREAM, 0 | IPPROTO_TCP) => SocketKind::Tcp,
        (SOCK_DGRAM, 0 | IPPROTO_UDP) => SocketKind::Udp,
        (SOCK_DGRAM, IPPROTO_ICMP) => SocketKind::Icmp,
        _ => return INVALID_SOCKET,
    };
    match ops.socket_create(kind) {
        Ok(h) => u64::from(h) << 2,
        Err(_) => INVALID_SOCKET,
    }
}

fn ws_connect(ops: &dyn SyscallHost, s: u64, name: u64, namelen: u64) -> u64 {
    let (Some(h), Some((ip, port))) = (ws_handle(s), read_sockaddr_in(ops, name, namelen)) else {
        return SOCKET_ERROR;
    };
    match ops.socket_connect(h, ip, port) {
        Ok(()) => 0,
        Err(_) => SOCKET_ERROR,
    }
}

fn ws_send(ops: &dyn SyscallHost, s: u64, buf: u64, len: u64) -> u64 {
    let Some(h) = ws_handle(s) else {
        return SOCKET_ERROR;
    };
    let len = len as u32 as usize;
    if len > MAX_DGRAM {
        return SOCKET_ERROR;
    }
    let mut kbuf = [0u8; MAX_DGRAM];
    if len > 0 && ops.copy_from_user(&mut kbuf[..len], buf).is_err() {
        return SOCKET_ERROR;
    }
    match ops.write_handle(h, &kbuf[..len]) {
        Ok(n) => n as u64,
        Err(_) => SOCKET_ERROR,
    }
}

fn ws_recv(ops: &dyn SyscallHost, s: u64, buf: u64, len: u64) -> u64 {
    let Some(h) = ws_handle(s) else {
        return SOCKET_ERROR;
    };
    let want = (len as u32 as usize).min(MAX_DGRAM);
    let mut kbuf = [0u8; MAX_DGRAM];
    let Ok(n) = ops.read_handle(h, &mut kbuf[..want]) else {
        return SOCKET_ERROR;
    };
    if n > 0 && ops.copy_to_user(buf, &kbuf[..n]).is_err() {
        return SOCKET_ERROR;
    }
    n as u64
}

fn ws_bind(ops: &dyn SyscallHost, s: u64, name: u64, namelen: u64) -> u64 {
    let (Some(h), Some((_ip, port))) = (ws_handle(s), read_sockaddr_in(ops, name, namelen)) else {
        return SOCKET_ERROR;
    };
    match ops.socket_bind(h, port) {
        Ok(()) => 0,
        Err(_) => SOCKET_ERROR,
    }
}

fn ws_sendto(ops: &dyn SyscallHost, s: u64, buf: u64, len: u64, user_rsp: u64) -> u64 {
    let len = len as u32 as usize;
    let (Ok(to_ptr), Ok(to_len)) = (
        read_user_u64(ops, user_rsp.wrapping_add(0x28)),
        read_user_u64(ops, user_rsp.wrapping_add(0x30)),
    ) else {
        return SOCKET_ERROR;
    };
    let (Some(h), Some((ip, port))) = (ws_handle(s), read_sockaddr_in(ops, to_ptr, to_len)) else {
        return SOCKET_ERROR;
    };
    if len > MAX_DGRAM {
        return SOCKET_ERROR;
    }
    let mut kbuf = [0u8; MAX_DGRAM];
    if len > 0 && ops.copy_from_user(&mut kbuf[..len], buf).is_err() {
        return SOCKET_ERROR;
    }
    match ops.socket_send_to(h, ip, port, &kbuf[..len]) {
        Ok(n) => n as u64,
        Err(_) => SOCKET_ERROR,
    }
}

fn ws_recvfrom(ops: &dyn SyscallHost, s: u64, buf: u64, len: u64, user_rsp: u64) -> u64 {
    let want = (len as u32 as usize).min(MAX_DGRAM);
    let (Ok(from_ptr), Ok(fromlen_ptr)) = (
        read_user_u64(ops, user_rsp.wrapping_add(0x28)),
        read_user_u64(ops, user_rsp.wrapping_add(0x30)),
    ) else {
        return SOCKET_ERROR;
    };
    let Some(h) = ws_handle(s) else {
        return SOCKET_ERROR;
    };
    let mut kbuf = [0u8; MAX_DGRAM];
    let Ok((n, ip, port)) = ops.socket_recv_from(h, &mut kbuf[..want]) else {
        return SOCKET_ERROR;
    };
    if ops.copy_to_user(buf, &kbuf[..n]).is_err() {
        return SOCKET_ERROR;
    }
    if from_ptr != 0 {
        let mut sa = [0u8; SOCKADDR_IN_LEN];
        sa[0..2].copy_from_slice(&(AF_INET as u16).to_le_bytes());
        sa[2..4].copy_from_slice(&port.to_be_bytes());
        sa[4..8].copy_from_slice(&ip);
        if ops.copy_to_user(from_ptr, &sa).is_err() {
            return SOCKET_ERROR;
        }
        if fromlen_ptr != 0
            && ops
                .copy_to_user(fromlen_ptr, &(SOCKADDR_IN_LEN as u32).to_le_bytes())
                .is_err()
        {
            return SOCKET_ERROR;
        }
    }
    n as u64
}

fn k32_heap_alloc(ops: &dyn SyscallHost, heap: u64, _flags: u64, bytes_raw: u64) -> u64 {
    if heap == 0 {
        return 0;
    }
    let Ok(user_bytes) = usize::try_from(bytes_raw) else {
        return 0;
    };
    let Some(needed) = user_bytes.max(1).checked_add(16) else {
        return 0;
    };
    let total = (needed + (PAGE_SIZE - 1)) & !(PAGE_SIZE - 1);
    let perms = MapPerms {
        read: true,
        write: true,
        exec: false,
    };
    let Ok(base) = ops.reserve_memory(None, total, perms) else {
        return 0;
    };
    if ops.commit_memory(base, total).is_err() {
        let _ = ops.free_memory(base, total);
        return 0;
    }
    let mut hdr = [0u8; 16];
    hdr[0..8].copy_from_slice(&HEAP_BLOCK_MAGIC.to_le_bytes());
    hdr[8..16].copy_from_slice(&(total as u64).to_le_bytes());
    if ops.copy_to_user(base, &hdr).is_err() {
        let _ = ops.free_memory(base, total);
        return 0;
    }
    base + 16
}

fn k32_heap_free(ops: &dyn SyscallHost, heap: u64, _flags: u64, ptr: u64) -> u64 {
    if heap == 0 || ptr < 16 {
        return 0;
    }
    if ptr == 0 {
        return 1;
    }
    let base = ptr - 16;
    let mut hdr = [0u8; 16];
    if ops.copy_from_user(&mut hdr, base).is_err() {
        return 0;
    }
    let magic = u64::from_le_bytes([
        hdr[0], hdr[1], hdr[2], hdr[3], hdr[4], hdr[5], hdr[6], hdr[7],
    ]);
    let total = u64::from_le_bytes([
        hdr[8], hdr[9], hdr[10], hdr[11], hdr[12], hdr[13], hdr[14], hdr[15],
    ]) as usize;
    if magic != HEAP_BLOCK_MAGIC || total == 0 {
        return 0;
    }
    match ops.free_memory(base, total) {
        Ok(()) => 1,
        Err(_) => 0,
    }
}

fn k32_create_file_a(
    ops: &dyn SyscallHost,
    path_ptr: u64,
    desired_access: u64,
    user_rsp: u64,
) -> u64 {
    if path_ptr == 0 {
        return INVALID_HANDLE_VALUE;
    }
    let Ok(disp_raw) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        return INVALID_HANDLE_VALUE;
    };
    let disp = disp_raw as u32;
    let (create, truncate) = match disp {
        1 => (true, false),  // CREATE_NEW
        2 => (true, true),   // CREATE_ALWAYS
        3 => (false, false), // OPEN_EXISTING
        4 => (true, false),  // OPEN_ALWAYS
        5 => (false, true),  // TRUNCATE_EXISTING
        _ => return INVALID_HANDLE_VALUE,
    };

    let mut raw = [0u8; 256];
    let mut len = 0usize;
    while len < raw.len() {
        let mut b = [0u8; 1];
        if ops.copy_from_user(&mut b, path_ptr + len as u64).is_err() {
            return INVALID_HANDLE_VALUE;
        }
        if b[0] == 0 {
            break;
        }
        raw[len] = if b[0] == b'\\' { b'/' } else { b[0] };
        len += 1;
    }
    if len == 0 || len == raw.len() {
        return INVALID_HANDLE_VALUE;
    }
    let Ok(raw_str) = core::str::from_utf8(&raw[..len]) else {
        return INVALID_HANDLE_VALUE;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(path_str) = translate_win_path(raw_str, cwd_opt, &mut vfs_buf) else {
        return INVALID_HANDLE_VALUE;
    };
    let writable = (desired_access as u32 & 0x4000_0002) != 0 || create || truncate;
    match ops.open_file(path_str, create, truncate, writable) {
        Ok(h) => u64::from(h) << 2,
        Err(_) => INVALID_HANDLE_VALUE,
    }
}

fn k32_read_file(
    ops: &dyn SyscallHost,
    handle: u64,
    buf_ptr: u64,
    len_raw: u64,
    read_out_ptr: u64,
) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return 0;
    };
    let want = len_raw as u32 as usize;
    let mut total = 0usize;
    let mut chunk = [0u8; IO_CHUNK_SIZE];
    while total < want {
        let step = (want - total).min(IO_CHUNK_SIZE);
        match ops.read_handle(kh, &mut chunk[..step]) {
            Ok(0) => break,
            Ok(n) => {
                if ops.copy_to_user(buf_ptr + total as u64, &chunk[..n]).is_err() {
                    return 0;
                }
                total += n;
                if n < step {
                    break;
                }
            }
            Err(_) => return 0,
        }
    }
    if read_out_ptr != 0
        && ops
            .copy_to_user(read_out_ptr, &(total as u32).to_le_bytes())
            .is_err()
    {
        return 0;
    }
    1
}

fn copy_parts<'a>(parts: &[&str], out: &'a mut [u8; 264]) -> Result<&'a str, HostError> {
    let mut pos = 0usize;
    for p in parts {
        let b = p.as_bytes();
        if pos.checked_add(b.len()).is_none_or(|end| end > out.len()) {
            return Err(HostError::InvalidArgument);
        }
        out[pos..pos + b.len()].copy_from_slice(b);
        pos += b.len();
    }
    core::str::from_utf8(&out[..pos]).map_err(|_| HostError::InvalidArgument)
}

/// Translates a Windows DOS or NT path (`C:\...`, `\??\C:\...`, `Z:\...`, relative)
/// into a neutral VFS path (`C:` -> `/c`, `Z:` -> `/`).
pub(crate) fn translate_win_path<'a>(
    raw_input: &str,
    cwd_neutral: Option<&str>,
    out: &'a mut [u8; 264],
) -> Result<&'a str, HostError> {
    if raw_input.is_empty() || raw_input.len() > 256 {
        return Err(HostError::InvalidArgument);
    }
    let mut norm_slashes = [0u8; 256];
    for (i, &b) in raw_input.as_bytes().iter().enumerate() {
        if b == 0 {
            return Err(HostError::InvalidArgument);
        }
        norm_slashes[i] = if b == b'\\' { b'/' } else { b };
    }
    let Ok(mut s) = core::str::from_utf8(&norm_slashes[..raw_input.len()]) else {
        return Err(HostError::InvalidArgument);
    };

    if let Some(rest) = s.strip_prefix("/??/").or_else(|| s.strip_prefix("//?/")) {
        s = rest;
    }
    if s.is_empty() {
        return Err(HostError::InvalidArgument);
    }

    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        let drive = bytes[0].to_ascii_uppercase();
        let rest = &s[2..];
        return match drive {
            b'C' => {
                if rest.is_empty() || rest == "/" {
                    copy_parts(&["/c"], out)
                } else if rest.starts_with('/') {
                    copy_parts(&["/c", rest], out)
                } else if cwd_neutral
                    .is_some_and(|c| c == "/c" || c.starts_with("/c/"))
                {
                    copy_parts(&[rest], out)
                } else {
                    copy_parts(&["/c/", rest], out)
                }
            }
            b'Z' => {
                if rest.is_empty() || rest == "/" {
                    copy_parts(&["/"], out)
                } else if rest.starts_with('/') {
                    copy_parts(&[rest], out)
                } else {
                    copy_parts(&["/", rest], out)
                }
            }
            _ => Err(HostError::NotFound),
        };
    }

    if s.starts_with('/') {
        let in_c_drive = cwd_neutral.is_none_or(|c| c == "/c" || c.starts_with("/c/"));
        if in_c_drive {
            if s == "/" {
                copy_parts(&["/c"], out)
            } else {
                copy_parts(&["/c", s], out)
            }
        } else {
            copy_parts(&[s], out)
        }
    } else {
        copy_parts(&[s], out)
    }
}

/// Converts a neutral normalized VFS path (`/c/...` or `/...`) into a DOS path (`C:\...` or `Z:\...`).
pub(crate) fn neutral_to_dos_path(
    neutral: &str,
    out: &mut [u8; 260],
) -> Result<usize, HostError> {
    if !neutral.starts_with('/') {
        return Err(HostError::InvalidArgument);
    }
    let (drive, sub) = if neutral == "/c" || neutral == "/c/" {
        (b'C', "")
    } else if let Some(rest) = neutral.strip_prefix("/c/") {
        (b'C', rest)
    } else if neutral == "/" {
        (b'Z', "")
    } else {
        (b'Z', &neutral[1..])
    };

    if 3usize.checked_add(sub.len()).is_none_or(|n| n >= out.len()) {
        return Err(HostError::InvalidArgument);
    }
    out[0] = drive;
    out[1] = b':';
    out[2] = b'\\';
    if sub.is_empty() {
        return Ok(3);
    }
    let mut len = 3usize;
    for &b in sub.as_bytes() {
        out[len] = if b == b'/' { b'\\' } else { b };
        len += 1;
    }
    Ok(len)
}

fn k32_get_current_directory_a(ops: &dyn SyscallHost, buf_len_raw: u64, buf_ptr: u64) -> u64 {
    let buf_len = buf_len_raw as u32 as usize;
    let mut nbuf = [0u8; 256];
    let Ok(nlen) = ops.get_cwd(&mut nbuf) else {
        return 0;
    };
    let Ok(nstr) = core::str::from_utf8(&nbuf[..nlen]) else {
        return 0;
    };
    let mut dos = [0u8; 260];
    let Ok(dlen) = neutral_to_dos_path(nstr, &mut dos) else {
        return 0;
    };
    if buf_len <= dlen {
        return (dlen + 1) as u64;
    }
    if buf_ptr == 0 {
        return 0;
    }
    dos[dlen] = 0;
    if ops.copy_to_user(buf_ptr, &dos[..dlen + 1]).is_err() {
        return 0;
    }
    dlen as u64
}

fn k32_set_current_directory_a(ops: &dyn SyscallHost, path_ptr: u64) -> u64 {
    if path_ptr == 0 {
        return 0;
    }
    let mut raw = [0u8; 256];
    let mut len = 0usize;
    while len < raw.len() {
        let mut b = [0u8; 1];
        if ops.copy_from_user(&mut b, path_ptr + len as u64).is_err() {
            return 0;
        }
        if b[0] == 0 {
            break;
        }
        raw[len] = b[0];
        len += 1;
    }
    if len == 0 || len == raw.len() {
        return 0;
    }
    let Ok(raw_str) = core::str::from_utf8(&raw[..len]) else {
        return 0;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(vfs_path) = translate_win_path(raw_str, cwd_opt, &mut vfs_buf) else {
        return 0;
    };
    if ops.set_cwd(vfs_path).is_ok() { 1 } else { 0 }
}

fn read_user_cstr_256(ops: &dyn SyscallHost, ptr: u64, out: &mut [u8; 256]) -> Option<usize> {
    if ptr == 0 {
        return None;
    }
    let mut len = 0usize;
    while len < out.len() {
        let mut b = [0u8; 1];
        ops.copy_from_user(&mut b, ptr.checked_add(len as u64)?)
            .ok()?;
        if b[0] == 0 {
            break;
        }
        out[len] = b[0];
        len += 1;
    }
    if len == 0 || len == out.len() {
        return None;
    }
    Some(len)
}

fn k32_create_directory_a(ops: &dyn SyscallHost, path_ptr: u64) -> u64 {
    let mut raw = [0u8; 256];
    let Some(len) = read_user_cstr_256(ops, path_ptr, &mut raw) else {
        return 0;
    };
    let Ok(raw_str) = core::str::from_utf8(&raw[..len]) else {
        return 0;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(vfs_path) = translate_win_path(raw_str, cwd_opt, &mut vfs_buf) else {
        return 0;
    };
    if ops.create_dir(vfs_path).is_ok() { 1 } else { 0 }
}

fn k32_delete_file_a(ops: &dyn SyscallHost, path_ptr: u64) -> u64 {
    let mut raw = [0u8; 256];
    let Some(len) = read_user_cstr_256(ops, path_ptr, &mut raw) else {
        return 0;
    };
    let Ok(raw_str) = core::str::from_utf8(&raw[..len]) else {
        return 0;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(vfs_path) = translate_win_path(raw_str, cwd_opt, &mut vfs_buf) else {
        return 0;
    };
    if ops.remove_path(vfs_path).is_ok() { 1 } else { 0 }
}

fn k32_move_file_a(ops: &dyn SyscallHost, old_ptr: u64, new_ptr: u64) -> u64 {
    let mut old_raw = [0u8; 256];
    let mut new_raw = [0u8; 256];
    let Some(old_len) = read_user_cstr_256(ops, old_ptr, &mut old_raw) else {
        return 0;
    };
    let Some(new_len) = read_user_cstr_256(ops, new_ptr, &mut new_raw) else {
        return 0;
    };
    let (Ok(old_str), Ok(new_str)) = (
        core::str::from_utf8(&old_raw[..old_len]),
        core::str::from_utf8(&new_raw[..new_len]),
    ) else {
        return 0;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut old_vfs_buf = [0u8; 264];
    let mut new_vfs_buf = [0u8; 264];
    let (Ok(old_vfs), Ok(new_vfs)) = (
        translate_win_path(old_str, cwd_opt, &mut old_vfs_buf),
        translate_win_path(new_str, cwd_opt, &mut new_vfs_buf),
    ) else {
        return 0;
    };
    if ops.rename_path(old_vfs, new_vfs, false).is_ok() {
        1
    } else {
        0
    }
}

fn k32_set_file_pointer(
    ops: &dyn SyscallHost,
    handle: u64,
    dist_low_raw: u64,
    dist_high_ptr: u64,
    method_raw: u64,
) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return INVALID_SET_FILE_POINTER;
    };
    let distance: i64 = if dist_high_ptr == 0 {
        i64::from(dist_low_raw as u32 as i32)
    } else {
        let mut hi_bytes = [0u8; 4];
        if ops.copy_from_user(&mut hi_bytes, dist_high_ptr).is_err() {
            return INVALID_SET_FILE_POINTER;
        }
        let hi = i64::from(i32::from_le_bytes(hi_bytes));
        let lo = i64::from(dist_low_raw as u32);
        (hi << 32) | lo
    };

    let whence = match method_raw as u32 {
        0 => {
            let Ok(pos) = u64::try_from(distance) else {
                return INVALID_SET_FILE_POINTER;
            };
            SeekWhence::Start(pos)
        }
        1 => SeekWhence::Current(distance),
        2 => SeekWhence::End(distance),
        _ => return INVALID_SET_FILE_POINTER,
    };

    let Ok(new_pos) = ops.seek_handle(kh, whence) else {
        return INVALID_SET_FILE_POINTER;
    };
    if dist_high_ptr != 0 {
        let new_hi = ((new_pos >> 32) as u32).to_le_bytes();
        if ops.copy_to_user(dist_high_ptr, &new_hi).is_err() {
            return INVALID_SET_FILE_POINTER;
        }
    }
    new_pos & 0xFFFF_FFFF
}

fn k32_set_end_of_file(ops: &dyn SyscallHost, handle: u64) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return 0;
    };
    let Ok(cur_pos) = ops.seek_handle(kh, SeekWhence::Current(0)) else {
        return 0;
    };
    if ops.truncate_handle(kh, cur_pos).is_ok() {
        1
    } else {
        0
    }
}

/// 64-bit return dispatcher: Winsock calls return `SOCKET`/`int` values, every
/// other service returns an `NTSTATUS` zero-extended.
pub fn dispatch64(
    ops: &dyn SyscallHost,
    ssn: u64,
    r10: u64,
    rdx: u64,
    r8: u64,
    r9: u64,
    user_rsp: u64,
) -> u64 {
    match ssn {
        SSN_WS_STARTUP | SSN_WS_CLEANUP => 0,
        SSN_WS_SOCKET => ws_socket(ops, r10, rdx, r8),
        SSN_WS_BIND => ws_bind(ops, r10, rdx, r8),
        SSN_WS_SENDTO => ws_sendto(ops, r10, rdx, r8, user_rsp),
        SSN_WS_RECVFROM => ws_recvfrom(ops, r10, rdx, r8, user_rsp),
        SSN_WS_CLOSESOCKET => {
            if nt_close(ops, r10) == STATUS_SUCCESS {
                0
            } else {
                SOCKET_ERROR
            }
        }
        SSN_WS_CONNECT => ws_connect(ops, r10, rdx, r8),
        SSN_WS_SEND => ws_send(ops, r10, rdx, r8),
        SSN_WS_RECV => ws_recv(ops, r10, rdx, r8),
        SSN_K32_HEAP_ALLOC => k32_heap_alloc(ops, r10, rdx, r8),
        SSN_K32_HEAP_FREE => k32_heap_free(ops, r10, rdx, r8),
        SSN_K32_SLEEP => {
            ops.sleep_ns((r10 as u32 as u64).saturating_mul(1_000_000));
            0
        }
        SSN_K32_GET_TICK_COUNT64 => ops.monotonic_ms(),
        SSN_K32_CREATE_FILE_A => k32_create_file_a(ops, r10, rdx, user_rsp),
        SSN_K32_READ_FILE => k32_read_file(ops, r10, rdx, r8, r9),
        SSN_K32_GET_CURRENT_DIRECTORY_A => k32_get_current_directory_a(ops, r10, rdx),
        SSN_K32_SET_CURRENT_DIRECTORY_A => k32_set_current_directory_a(ops, r10),
        SSN_K32_CREATE_DIRECTORY_A => k32_create_directory_a(ops, r10),
        SSN_K32_MOVE_FILE_A => k32_move_file_a(ops, r10, rdx),
        SSN_K32_SET_FILE_POINTER => k32_set_file_pointer(ops, r10, rdx, r8, r9),
        SSN_K32_SET_END_OF_FILE => k32_set_end_of_file(ops, r10),
        SSN_K32_DELETE_FILE_A => k32_delete_file_a(ops, r10),
        _ => u64::from(dispatch(ops, ssn, r10, rdx, r8, r9, user_rsp)),
    }
}

pub fn dispatch(
    ops: &dyn SyscallHost,
    ssn: u64,
    r10: u64,
    rdx: u64,
    r8: u64,
    r9: u64,
    user_rsp: u64,
) -> u32 {
    match ssn {
        SSN_NT_READ_FILE => nt_read_file(ops, r10, user_rsp),
        SSN_NT_WRITE_FILE => nt_write_file(ops, r10, user_rsp),
        SSN_NT_CLOSE => nt_close(ops, r10),
        SSN_NT_ALLOCATE_VIRTUAL_MEMORY => nt_allocate_virtual_memory(ops, r10, rdx, r9, user_rsp),
        SSN_NT_OPEN_FILE => nt_open_or_create_file(ops, r10, rdx, r8, r9, false),
        SSN_NT_CREATE_FILE => nt_open_or_create_file(ops, r10, rdx, r8, r9, true),
        SSN_WIN32K_FILL_RECT => win32k_fill_rect(ops, rdx, r8),
        SSN_NT_TERMINATE_PROCESS => {
            if r10 != 0 && r10 != NT_CURRENT_PROCESS {
                return STATUS_INVALID_HANDLE;
            }
            ops.exit_process(rdx as i32);
        }
        _ => STATUS_NOT_IMPLEMENTED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_c_and_z_drives_and_rejects_unknown() {
        let mut buf = [0u8; 264];
        assert_eq!(
            translate_win_path("C:\\", Some("/c"), &mut buf).unwrap(),
            "/c"
        );
        assert_eq!(
            translate_win_path("C:\\Windows\\system.ini", Some("/"), &mut buf).unwrap(),
            "/c/Windows/system.ini"
        );
        assert_eq!(
            translate_win_path("\\??\\c:\\Temp\\win32.txt", Some("/"), &mut buf).unwrap(),
            "/c/Temp/win32.txt"
        );
        assert_eq!(
            translate_win_path("Z:\\boot\\limine\\limine.conf", Some("/c"), &mut buf).unwrap(),
            "/boot/limine/limine.conf"
        );
        assert_eq!(
            translate_win_path("\\??\\Z:\\tmp\\shared.txt", Some("/c"), &mut buf).unwrap(),
            "/tmp/shared.txt"
        );
        assert_eq!(
            translate_win_path("\\Windows\\System32", Some("/c/Temp"), &mut buf).unwrap(),
            "/c/Windows/System32"
        );
        assert_eq!(
            translate_win_path("\\boot\\roket-kernel", Some("/boot"), &mut buf).unwrap(),
            "/boot/roket-kernel"
        );
        assert_eq!(
            translate_win_path("notes.txt", Some("/c/Temp"), &mut buf).unwrap(),
            "notes.txt"
        );
        assert_eq!(
            translate_win_path("X:\\missing.txt", Some("/c"), &mut buf).unwrap_err(),
            HostError::NotFound
        );
    }

    #[test]
    fn converts_neutral_paths_to_dos_respecting_c_boundary() {
        let mut dos = [0u8; 260];
        let n = neutral_to_dos_path("/c", &mut dos).unwrap();
        assert_eq!(&dos[..n], b"C:\\");

        let n = neutral_to_dos_path("/c/Temp/sub", &mut dos).unwrap();
        assert_eq!(&dos[..n], b"C:\\Temp\\sub");

        let n = neutral_to_dos_path("/", &mut dos).unwrap();
        assert_eq!(&dos[..n], b"Z:\\");

        // `/config` must map to `Z:\config`, NEVER `C:\onfig`.
        let n = neutral_to_dos_path("/config", &mut dos).unwrap();
        assert_eq!(&dos[..n], b"Z:\\config");
    }
}
