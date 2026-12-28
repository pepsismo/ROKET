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
const SSN_WIN32K_SET_TEXT_COLOR: u64 = 0x1002;
const SSN_WIN32K_SET_BK_COLOR: u64 = 0x1003;
const SSN_WIN32K_SET_BK_MODE: u64 = 0x1004;
const SSN_WIN32K_TEXT_OUT_A: u64 = 0x1005;

// Winsock (`ws2_32.dll`) internal syscalls (see docs/specs/macos-windows-sockets.md).
const SSN_WS_SOCKET: u64 = 0x1010;
const SSN_WS_BIND: u64 = 0x1011;
const SSN_WS_SENDTO: u64 = 0x1012;
const SSN_WS_RECVFROM: u64 = 0x1013;
const SSN_WS_CLOSESOCKET: u64 = 0x1014;
const SSN_WS_CONNECT: u64 = 0x1015;
const SSN_WS_SEND: u64 = 0x1016;
const SSN_WS_RECV: u64 = 0x1017;
const SSN_WS_LISTEN: u64 = 0x1018;
const SSN_WS_ACCEPT: u64 = 0x1019;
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
const SSN_K32_GET_ENV_VAR_A: u64 = 0x103D;
const SSN_K32_GET_FILE_ATTR_A: u64 = 0x103E;
const SSN_K32_REMOVE_DIR_A: u64 = 0x103F;
const SSN_K32_FIND_FIRST_FILE_A: u64 = 0x1040;
const SSN_K32_FIND_NEXT_FILE_A: u64 = 0x1041;
const SSN_K32_FIND_CLOSE: u64 = 0x1042;
const SSN_K32_WAIT_FOR_SINGLE_OBJECT: u64 = 0x1043;
const SSN_K32_CREATE_PROCESS_A: u64 = 0x1044;
const SSN_K32_CREATE_PIPE: u64 = 0x1045;
const SSN_K32_CREATE_EVENT_A: u64 = 0x1046;
const SSN_K32_SET_EVENT: u64 = 0x1047;
const SSN_K32_RESET_EVENT: u64 = 0x1048;
const SSN_K32_CREATE_THREAD: u64 = 0x1049;
const SSN_K32_EXIT_THREAD: u64 = 0x104A;
const SSN_K32_CREATE_FILE_MAPPING_A: u64 = 0x104B;
const SSN_K32_MAP_VIEW_OF_FILE: u64 = 0x104C;
const SSN_K32_FLUSH_VIEW_OF_FILE: u64 = 0x104D;
const SSN_K32_UNMAP_VIEW_OF_FILE: u64 = 0x104E;

// Advapi32 Registry + Kernel32 CRT runtime services (see docs/specs/procfs-msvcrt-and-registry.md).
const SSN_ADV_REG_CREATE_KEY_EX_A: u64 = 0x1050;
const SSN_ADV_REG_OPEN_KEY_EX_A: u64 = 0x1051;
const SSN_ADV_REG_SET_VALUE_EX_A: u64 = 0x1052;
const SSN_ADV_REG_QUERY_VALUE_EX_A: u64 = 0x1053;
const SSN_ADV_REG_DELETE_VALUE_A: u64 = 0x1054;
const SSN_ADV_REG_CLOSE_KEY: u64 = 0x1055;
const SSN_K32_VIRTUAL_PROTECT: u64 = 0x1056;
const SSN_K32_VIRTUAL_QUERY: u64 = 0x1057;
const SSN_K32_GET_MODULE_HANDLE_A: u64 = 0x1058;
const SSN_K32_LOAD_LIBRARY_A: u64 = 0x1059;
const SSN_K32_GET_PROC_ADDRESS: u64 = 0x105A;
const SSN_K32_GET_EXIT_CODE_PROCESS: u64 = 0x105B;

const INVALID_SET_FILE_POINTER: u64 = 0xFFFF_FFFF;
const INVALID_FILE_ATTRIBUTES: u64 = 0xFFFF_FFFF;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0000_0010;
const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x0000_0020;
const PEB_USER_VADDR: u64 = 0x0000_7FFF_E000_0000;
const TEB_USER_VADDR: u64 = 0x0000_7FFF_E000_1000;
const WIN_STD_INPUT_HANDLE: u64 = 0x0001_0000;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_BROKEN_PIPE: u32 = 109;
const ERROR_ALREADY_EXISTS: u32 = 183;
const STACK_SIZE_PARAM_IS_A_RESERVATION: u32 = 0x0001_0000;

const PAGE_WRITECOPY: u32 = 0x08;
const SEC_FLAGS_MASK: u32 = 0x1D00_0000; // SEC_IMAGE | SEC_RESERVE | SEC_COMMIT | SEC_NOCACHE

const FILE_MAP_COPY: u32 = 0x0000_0001;
const FILE_MAP_WRITE: u32 = 0x0000_0002;
const FILE_MAP_READ: u32 = 0x0000_0004;
const WAIT_OBJECT_0: u64 = 0;
const WAIT_TIMEOUT: u64 = 258;
const WAIT_FAILED: u64 = 0xFFFF_FFFF;
const WIN_INFINITE: u32 = 0xFFFF_FFFF;

#[repr(C)]
#[derive(Clone, Copy)]
struct Win32FindDataA {
    dw_file_attributes: u32,
    ft_times: [u32; 6],
    n_file_size_high: u32,
    n_file_size_low: u32,
    dw_reserved0: u32,
    dw_reserved1: u32,
    c_file_name: [u8; 260],
    c_alternate_file_name: [u8; 14],
    _pad: [u8; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ProcessInformation64 {
    h_process: u64,
    h_thread: u64,
    dw_process_id: u32,
    dw_thread_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MemoryBasicInformation64 {
    base_address: u64,
    allocation_base: u64,
    allocation_protect: u32,
    partition_id: u16,
    _pad0: u16,
    region_size: u64,
    state: u32,
    protect: u32,
    region_type: u32,
    _pad1: u32,
}

const _: () = assert!(size_of::<MemoryBasicInformation64>() == 48);
const _: () = assert!(offset_of!(MemoryBasicInformation64, region_size) == 0x18);
const _: () = assert!(offset_of!(MemoryBasicInformation64, protect) == 0x24);

const _: () = assert!(size_of::<Win32FindDataA>() == 320);
const _: () = assert!(offset_of!(Win32FindDataA, n_file_size_low) == 32);
const _: () = assert!(offset_of!(Win32FindDataA, c_file_name) == 44);
const _: () = assert!(offset_of!(Win32FindDataA, c_alternate_file_name) == 304);
const _: () = assert!(size_of::<ProcessInformation64>() == 24);
const _: () = assert!(offset_of!(ProcessInformation64, dw_process_id) == 16);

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

fn set_teb_last_error(ops: &dyn SyscallHost, code: u32) {
    let teb_base = ops.current_teb_base();
    let target = if teb_base != 0 { teb_base } else { TEB_USER_VADDR };
    let _ = ops.copy_to_user(target + 0x68, &code.to_le_bytes());
}

/// Translates a Windows `HANDLE` (multiples of 4: `0x4` -> `HandleId(1)`, plus
/// `WIN_STD_INPUT_HANDLE` -> `HandleId(0)`) into a neutral kernel handle index.
fn translate_win_handle(handle: u64) -> Result<u32, u32> {
    if handle == WIN_STD_INPUT_HANDLE {
        return Ok(0);
    }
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

const SCREEN_HDC: u64 = 0x0001_0001;
const CLR_INVALID: u32 = 0xFFFF_FFFF;
const GDI_TRANSPARENT: u32 = 1;
const GDI_OPAQUE: u32 = 2;
const PEB_GDI_TEXT_COLOR_OFF: u64 = 0x1D0;
const PEB_GDI_BK_COLOR_OFF: u64 = 0x1D4;
const PEB_GDI_BK_MODE_OFF: u64 = 0x1D8;

#[inline]
fn colorref_to_rgb(c: u32) -> u32 {
    let r = c & 0xFF;
    let g = (c >> 8) & 0xFF;
    let b = (c >> 16) & 0xFF;
    (r << 16) | (g << 8) | b
}

fn current_peb_vaddr(ops: &dyn SyscallHost) -> Option<u64> {
    let teb = ops.current_teb_base();
    read_user_u64(ops, teb.wrapping_add(0x60)).ok().filter(|&p| p != 0)
}

fn read_peb_u32(ops: &dyn SyscallHost, peb: u64, off: u64) -> Option<u32> {
    let mut raw = [0u8; 4];
    ops.copy_from_user(&mut raw, peb.wrapping_add(off)).ok()?;
    Some(u32::from_le_bytes(raw))
}

fn write_peb_u32(ops: &dyn SyscallHost, peb: u64, off: u64, val: u32) -> bool {
    ops.copy_to_user(peb.wrapping_add(off), &val.to_le_bytes()).is_ok()
}

fn win32k_set_dc_color(ops: &dyn SyscallHost, hdc: u64, color_raw: u64, peb_off: u64) -> u32 {
    if (hdc & 0xFFFF_FFFF) != SCREEN_HDC {
        return CLR_INVALID;
    }
    let Some(peb) = current_peb_vaddr(ops) else {
        return CLR_INVALID;
    };
    let Some(prev) = read_peb_u32(ops, peb, peb_off) else {
        return CLR_INVALID;
    };
    let next = (color_raw as u32) & 0x00FF_FFFF;
    if !write_peb_u32(ops, peb, peb_off, next) {
        return CLR_INVALID;
    }
    prev
}

fn win32k_set_bk_mode(ops: &dyn SyscallHost, hdc: u64, mode_raw: u64) -> u32 {
    let mode = mode_raw as u32;
    if mode != GDI_TRANSPARENT && mode != GDI_OPAQUE {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    if (hdc & 0xFFFF_FFFF) != SCREEN_HDC {
        return 0;
    }
    let Some(peb) = current_peb_vaddr(ops) else {
        return 0;
    };
    let Some(prev) = read_peb_u32(ops, peb, PEB_GDI_BK_MODE_OFF) else {
        return 0;
    };
    if !write_peb_u32(ops, peb, PEB_GDI_BK_MODE_OFF, mode) {
        return 0;
    }
    prev
}

fn win32k_text_out_a(
    ops: &dyn SyscallHost,
    hdc: u64,
    x_raw: u64,
    y_raw: u64,
    str_ptr: u64,
    user_rsp: u64,
) -> u32 {
    if (hdc & 0xFFFF_FFFF) != SCREEN_HDC {
        return 0;
    }
    let Ok(count_u64) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        return 0;
    };
    let count_i32 = count_u64 as i32;
    if count_i32 < 0 {
        return 0;
    }
    if count_i32 == 0 {
        return 1;
    }
    if str_ptr == 0 {
        return 0;
    }
    let x = x_raw as i32;
    let y = y_raw as i32;
    if x < 0 || y < 0 {
        return 0;
    }
    let Some(peb) = current_peb_vaddr(ops) else {
        return 0;
    };
    let text_color = read_peb_u32(ops, peb, PEB_GDI_TEXT_COLOR_OFF).unwrap_or(0);
    let bk_color = read_peb_u32(ops, peb, PEB_GDI_BK_COLOR_OFF).unwrap_or(0x00FF_FFFF);
    let bk_mode = read_peb_u32(ops, peb, PEB_GDI_BK_MODE_OFF).unwrap_or(GDI_OPAQUE);

    let len = (count_i32 as usize).min(256);
    let mut buf = [0u8; 256];
    if ops.copy_from_user(&mut buf[..len], str_ptr).is_err() {
        return 0;
    }
    let fg_rgb = colorref_to_rgb(text_color);
    let bg_rgb = if bk_mode == GDI_TRANSPARENT {
        None
    } else {
        Some(colorref_to_rgb(bk_color))
    };
    match ops.draw_text(x as u32, y as u32, &buf[..len], fg_rgb, bg_rgb) {
        Ok(()) => 1,
        Err(_) => 0,
    }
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

fn ws_listen(ops: &dyn SyscallHost, s: u64, backlog_raw: u64) -> u64 {
    let Some(h) = ws_handle(s) else {
        return SOCKET_ERROR;
    };
    let backlog = (backlog_raw as i32).max(1) as usize;
    match ops.socket_listen(h, backlog) {
        Ok(()) => 0,
        Err(_) => SOCKET_ERROR,
    }
}

fn ws_accept(ops: &dyn SyscallHost, s: u64, addr_ptr: u64, addrlen_ptr: u64) -> u64 {
    let Some(h) = ws_handle(s) else {
        return INVALID_SOCKET;
    };
    if addr_ptr != 0 && addrlen_ptr == 0 {
        return INVALID_SOCKET;
    }
    let mut caller_len = 0usize;
    if addr_ptr != 0 {
        let mut raw_len = [0u8; 4];
        if ops.copy_from_user(&mut raw_len, addrlen_ptr).is_err() {
            return INVALID_SOCKET;
        }
        let len_i32 = i32::from_le_bytes(raw_len);
        if len_i32 < 0 {
            return INVALID_SOCKET;
        }
        caller_len = len_i32 as usize;
    }

    let Ok((new_kh, rip, rport)) = ops.socket_accept(h) else {
        return INVALID_SOCKET;
    };

    if addr_ptr != 0 {
        let mut sa = [0u8; SOCKADDR_IN_LEN];
        sa[0..2].copy_from_slice(&(AF_INET as u16).to_le_bytes());
        sa[2..4].copy_from_slice(&rport.to_be_bytes());
        sa[4..8].copy_from_slice(&rip);
        let copy_len = caller_len.min(SOCKADDR_IN_LEN);
        if (copy_len > 0 && ops.copy_to_user(addr_ptr, &sa[..copy_len]).is_err())
            || ops
                .copy_to_user(addrlen_ptr, &(SOCKADDR_IN_LEN as u32).to_le_bytes())
                .is_err()
        {
            let _ = ops.close_handle(new_kh);
            return INVALID_SOCKET;
        }
    }
    u64::from(new_kh) << 2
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
    let is_pipe = ops.is_pipe_handle(kh);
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
                if is_pipe || n < step {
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
    if is_pipe && want > 0 && total == 0 {
        set_teb_last_error(ops, ERROR_BROKEN_PIPE);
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

fn k32_get_environment_variable_a(
    ops: &dyn SyscallHost,
    name_ptr: u64,
    buf_ptr: u64,
    size_raw: u64,
) -> u64 {
    let mut name_buf = [0u8; 256];
    let Some(name_len) = read_user_cstr_256(ops, name_ptr, &mut name_buf) else {
        return 0;
    };
    let Ok(target_name) = core::str::from_utf8(&name_buf[..name_len]) else {
        return 0;
    };
    let buf_cap = size_raw as u32 as usize;

    // Read PEB->ProcessParameters (+0x20) -> Environment (+0x80).
    let Ok(params_ptr) = read_user_u64(ops, PEB_USER_VADDR + 0x20) else {
        return 0;
    };
    if params_ptr == 0 {
        return 0;
    }
    let Ok(env_ptr) = read_user_u64(ops, params_ptr.wrapping_add(0x80)) else {
        return 0;
    };
    if env_ptr == 0 {
        return 0;
    }

    let mut cur = env_ptr;
    let mut entry = [0u8; 256];
    for _ in 0..64 {
        let mut elen = 0usize;
        while elen < entry.len() {
            let mut w = [0u8; 2];
            if ops.copy_from_user(&mut w, cur).is_err() {
                return 0;
            }
            cur = cur.wrapping_add(2);
            let ch = u16::from_le_bytes(w);
            if ch == 0 {
                break;
            }
            entry[elen] = if ch < 0x80 { ch as u8 } else { b'?' };
            elen += 1;
        }
        if elen == 0 {
            break;
        }
        let Ok(s) = core::str::from_utf8(&entry[..elen]) else {
            continue;
        };
        let Some(eq_idx) = s.find('=') else {
            continue;
        };
        let key = &s[..eq_idx];
        let val = &s[eq_idx + 1..];
        if key.eq_ignore_ascii_case(target_name) {
            let vbytes = val.as_bytes();
            if buf_cap <= vbytes.len() {
                return (vbytes.len() + 1) as u64;
            }
            if buf_ptr == 0 {
                return 0;
            }
            let mut out = [0u8; 257];
            out[..vbytes.len()].copy_from_slice(vbytes);
            out[vbytes.len()] = 0;
            if ops.copy_to_user(buf_ptr, &out[..vbytes.len() + 1]).is_err() {
                return 0;
            }
            return vbytes.len() as u64;
        }
    }
    0
}

fn k32_get_file_attributes_a(ops: &dyn SyscallHost, path_ptr: u64) -> u64 {
    let mut raw = [0u8; 256];
    let Some(len) = read_user_cstr_256(ops, path_ptr, &mut raw) else {
        return INVALID_FILE_ATTRIBUTES;
    };
    let Ok(raw_str) = core::str::from_utf8(&raw[..len]) else {
        return INVALID_FILE_ATTRIBUTES;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(vfs_path) = translate_win_path(raw_str, cwd_opt, &mut vfs_buf) else {
        return INVALID_FILE_ATTRIBUTES;
    };
    match ops.stat_path(vfs_path) {
        Some((true, _)) => u64::from(FILE_ATTRIBUTE_DIRECTORY),
        Some((false, _)) => u64::from(FILE_ATTRIBUTE_ARCHIVE),
        None => INVALID_FILE_ATTRIBUTES,
    }
}

fn k32_remove_directory_a(ops: &dyn SyscallHost, path_ptr: u64) -> u64 {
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
    if ops.remove_dir(vfs_path).is_ok() { 1 } else { 0 }
}

fn write_find_data(
    ops: &dyn SyscallHost,
    data_ptr: u64,
    name: &[u8],
    is_dir: bool,
    size: u64,
) -> bool {
    if data_ptr == 0 {
        return false;
    }
    let mut ffd = Win32FindDataA {
        dw_file_attributes: if is_dir {
            FILE_ATTRIBUTE_DIRECTORY
        } else {
            FILE_ATTRIBUTE_ARCHIVE
        },
        ft_times: [0; 6],
        n_file_size_high: (size >> 32) as u32,
        n_file_size_low: (size & 0xFFFF_FFFF) as u32,
        dw_reserved0: 0,
        dw_reserved1: 0,
        c_file_name: [0; 260],
        c_alternate_file_name: [0; 14],
        _pad: [0; 2],
    };
    let copy_len = name.len().min(259);
    ffd.c_file_name[..copy_len].copy_from_slice(&name[..copy_len]);
    // SAFETY: `Win32FindDataA` is `#[repr(C)]` (320 bytes) with all fields initialized.
    let raw = unsafe {
        core::slice::from_raw_parts(
            (&ffd as *const Win32FindDataA) as *const u8,
            size_of::<Win32FindDataA>(),
        )
    };
    ops.copy_to_user(data_ptr, raw).is_ok()
}

fn k32_find_first_file_a(ops: &dyn SyscallHost, pattern_ptr: u64, data_ptr: u64) -> u64 {
    if data_ptr == 0 {
        return INVALID_HANDLE_VALUE;
    }
    let mut raw = [0u8; 256];
    let Some(len) = read_user_cstr_256(ops, pattern_ptr, &mut raw) else {
        return INVALID_HANDLE_VALUE;
    };
    let Ok(raw_str) = core::str::from_utf8(&raw[..len]) else {
        return INVALID_HANDLE_VALUE;
    };
    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());
    let mut vfs_buf = [0u8; 264];
    let Ok(vfs_pat) = translate_win_path(raw_str, cwd_opt, &mut vfs_buf) else {
        return INVALID_HANDLE_VALUE;
    };

    let (dir_vfs, exact_leaf) = if vfs_pat == "*" || vfs_pat == "*.*" {
        (".", None)
    } else if let Some(d) = vfs_pat
        .strip_suffix("/*.*")
        .or_else(|| vfs_pat.strip_suffix("/*"))
    {
        (if d.is_empty() { "/" } else { d }, None)
    } else {
        match vfs_pat.rfind('/') {
            Some(0) => ("/", Some(&vfs_pat[1..])),
            Some(idx) => (&vfs_pat[..idx], Some(&vfs_pat[idx + 1..])),
            None => (".", Some(vfs_pat)),
        }
    };

    let Ok(kh) = ops.open_dir(dir_vfs) else {
        return INVALID_HANDLE_VALUE;
    };
    let mut name_buf = [0u8; 255];
    while let Ok(Some((nlen, is_dir))) = ops.next_dir_entry(kh, &mut name_buf) {
        let Ok(ename) = core::str::from_utf8(&name_buf[..nlen]) else {
            continue;
        };
        if let Some(want) = exact_leaf {
            if !ename.eq_ignore_ascii_case(want) {
                continue;
            }
            let mut drain = [0u8; 64];
            while let Ok(Some(_)) = ops.next_dir_entry(kh, &mut drain) {}
        }

        let mut full_buf = [0u8; 264];
        let size = if !is_dir
            && let Ok(full_p) = copy_parts(&[dir_vfs, "/", ename], &mut full_buf)
            && let Some((_, sz)) = ops.stat_path(full_p)
        {
            sz
        } else {
            0
        };

        if !write_find_data(ops, data_ptr, &name_buf[..nlen], is_dir, size) {
            let _ = ops.close_handle(kh);
            return INVALID_HANDLE_VALUE;
        }
        return u64::from(kh) << 2;
    }

    let _ = ops.close_handle(kh);
    INVALID_HANDLE_VALUE
}

fn k32_find_next_file_a(ops: &dyn SyscallHost, handle: u64, data_ptr: u64) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return 0;
    };
    let mut name_buf = [0u8; 255];
    let Ok(Some((nlen, is_dir))) = ops.next_dir_entry(kh, &mut name_buf) else {
        return 0;
    };
    if write_find_data(ops, data_ptr, &name_buf[..nlen], is_dir, 0) {
        1
    } else {
        0
    }
}

fn k32_find_close(ops: &dyn SyscallHost, handle: u64) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return 0;
    };
    if ops.close_handle(kh).is_ok() { 1 } else { 0 }
}

fn k32_wait_for_single_object(ops: &dyn SyscallHost, handle: u64, ms_raw: u64) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return WAIT_FAILED;
    };
    let ms = ms_raw as u32;
    let timeout_ns = if ms == WIN_INFINITE {
        None
    } else {
        Some(u64::from(ms).saturating_mul(1_000_000))
    };
    match ops.wait_handle(kh, timeout_ns) {
        Ok(()) => WAIT_OBJECT_0,
        Err(HostError::TimedOut) => WAIT_TIMEOUT,
        Err(_) => WAIT_FAILED,
    }
}

fn k32_create_pipe(
    ops: &dyn SyscallHost,
    read_out_ptr: u64,
    write_out_ptr: u64,
    size_raw: u64,
) -> u64 {
    if read_out_ptr == 0 || write_out_ptr == 0 {
        return 0;
    }
    let cap = if (size_raw as u32) == 0 {
        4096
    } else {
        (size_raw as u32 as usize).clamp(64, 65536)
    };
    let Ok((r_kh, w_kh)) = ops.create_pipe(cap) else {
        return 0;
    };
    if write_user_u64(ops, read_out_ptr, u64::from(r_kh) << 2).is_err()
        || write_user_u64(ops, write_out_ptr, u64::from(w_kh) << 2).is_err()
    {
        let _ = ops.close_handle(r_kh);
        let _ = ops.close_handle(w_kh);
        return 0;
    }
    1
}

fn k32_create_event_a(
    ops: &dyn SyscallHost,
    manual_raw: u64,
    initial_raw: u64,
    name_ptr: u64,
) -> u64 {
    let manual = (manual_raw as u32) != 0;
    let initial = (initial_raw as u32) != 0;
    let mut name_buf = [0u8; 256];
    let name_opt = if name_ptr != 0 {
        let Some(nlen) = read_user_cstr_256(ops, name_ptr, &mut name_buf) else {
            return 0;
        };
        if nlen == 0 {
            None
        } else {
            let Ok(s) = core::str::from_utf8(&name_buf[..nlen]) else {
                return 0;
            };
            Some(s)
        }
    } else {
        None
    };
    let Ok((kh, existed)) = ops.create_event(manual, initial, name_opt) else {
        return 0;
    };
    set_teb_last_error(ops, if existed { ERROR_ALREADY_EXISTS } else { 0 });
    u64::from(kh) << 2
}

fn k32_set_or_reset_event(ops: &dyn SyscallHost, handle: u64, signaled: bool) -> u64 {
    let Ok(kh) = translate_win_handle(handle) else {
        return 0;
    };
    if ops.set_event(kh, signaled).is_ok() {
        1
    } else {
        0
    }
}

fn k32_create_thread(
    ops: &dyn SyscallHost,
    stack_size_raw: u64,
    start_addr: u64,
    param: u64,
    user_rsp: u64,
) -> u64 {
    const USER_MAX: u64 = 0x0000_7FFF_FFFF_FFFF;
    const DEFAULT_THREAD_STACK: usize = 64 * 1024;
    const MIN_THREAD_STACK: usize = 16 * 1024;
    const MAX_THREAD_STACK: usize = 1024 * 1024;

    if start_addr == 0 || start_addr > USER_MAX {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let Ok(flags_u64) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let Ok(tid_out_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x30)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };

    let flags = flags_u64 as u32;
    if (flags & !STACK_SIZE_PARAM_IS_A_RESERVATION) != 0 {
        set_teb_last_error(ops, ERROR_NOT_SUPPORTED);
        return 0;
    }

    if tid_out_ptr != 0 {
        let mut probe = [0u8; 4];
        if ops.copy_from_user(&mut probe, tid_out_ptr).is_err() {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        }
    }

    let requested = if stack_size_raw == 0 {
        DEFAULT_THREAD_STACK
    } else {
        usize::try_from(stack_size_raw)
            .unwrap_or(MAX_THREAD_STACK)
            .clamp(MIN_THREAD_STACK, MAX_THREAD_STACK)
    };
    let aligned_stack = (requested + 0xFFF) & !0xFFF;

    let (new_tid, kh) = match ops.spawn_thread(aligned_stack, start_addr, param) {
        Ok(pair) => pair,
        Err(_) => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        }
    };

    if tid_out_ptr != 0
        && ops
            .copy_to_user(tid_out_ptr, &(new_tid as u32).to_le_bytes())
            .is_err()
    {
        let _ = ops.close_handle(kh);
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }

    u64::from(kh) << 2
}

fn k32_create_file_mapping_a(
    ops: &dyn SyscallHost,
    hfile_raw: u64,
    protect_raw: u64,
    max_size_high_raw: u64,
    user_rsp: u64,
) -> u64 {
    let Ok(max_size_low_u64) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let Ok(name_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x30)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };

    let protect = (protect_raw as u32) & !SEC_FLAGS_MASK;
    let writable = match protect {
        PAGE_READWRITE => true,
        PAGE_READONLY | PAGE_WRITECOPY => false,
        _ => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        }
    };

    let max_size_64 = ((max_size_high_raw & 0xFFFF_FFFF) << 32) | (max_size_low_u64 & 0xFFFF_FFFF);
    let Ok(max_size) = usize::try_from(max_size_64) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };

    let file_kh_opt = if hfile_raw == u64::MAX || hfile_raw == 0 {
        if max_size == 0 {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        }
        None
    } else {
        let Ok(kh) = translate_win_handle(hfile_raw) else {
            set_teb_last_error(ops, ERROR_INVALID_HANDLE);
            return 0;
        };
        Some(kh)
    };

    let mut name_raw = [0u8; 256];
    let name_opt = if name_ptr != 0 {
        let Some(nlen) = read_user_cstr_256(ops, name_ptr, &mut name_raw) else {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        };
        if nlen == 0 {
            None
        } else {
            let Ok(s) = core::str::from_utf8(&name_raw[..nlen]) else {
                set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
                return 0;
            };
            Some(s)
        }
    } else {
        None
    };

    match ops.create_section(file_kh_opt, max_size, writable, name_opt) {
        Ok((kh, existed)) => {
            set_teb_last_error(ops, if existed { ERROR_ALREADY_EXISTS } else { 0 });
            u64::from(kh) << 2
        }
        Err(HostError::PermissionDenied) => {
            set_teb_last_error(ops, ERROR_ACCESS_DENIED);
            0
        }
        Err(HostError::BadHandle) => {
            set_teb_last_error(ops, ERROR_INVALID_HANDLE);
            0
        }
        Err(_) => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            0
        }
    }
}

fn k32_map_view_of_file(
    ops: &dyn SyscallHost,
    hmap_raw: u64,
    access_raw: u64,
    off_high_raw: u64,
    off_low_raw: u64,
    user_rsp: u64,
) -> u64 {
    let Ok(kh) = translate_win_handle(hmap_raw) else {
        set_teb_last_error(ops, ERROR_INVALID_HANDLE);
        return 0;
    };
    let Ok(bytes_to_map_u64) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let Ok(bytes_to_map) = usize::try_from(bytes_to_map_u64) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let offset = ((off_high_raw & 0xFFFF_FFFF) << 32) | (off_low_raw & 0xFFFF_FFFF);
    if (offset & 0xFFF) != 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }

    let access = access_raw as u32;
    let copy_on_write = (access & FILE_MAP_COPY) != 0;
    let want_write = copy_on_write || (access & FILE_MAP_WRITE) != 0;
    let want_read = want_write || (access & FILE_MAP_READ) != 0;
    if !want_read {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let perms = MapPerms {
        read: true,
        write: want_write,
        exec: false,
    };

    match ops.map_section_view(kh, offset, bytes_to_map, perms, copy_on_write) {
        Ok(addr) => addr,
        Err(HostError::PermissionDenied) => {
            set_teb_last_error(ops, ERROR_ACCESS_DENIED);
            0
        }
        Err(HostError::BadHandle) => {
            set_teb_last_error(ops, ERROR_INVALID_HANDLE);
            0
        }
        Err(_) => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            0
        }
    }
}

fn k32_flush_view_of_file(ops: &dyn SyscallHost, addr: u64, len_raw: u64) -> u64 {
    let Ok(len) = usize::try_from(len_raw) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    match ops.flush_view(addr, len) {
        Ok(()) => 1,
        Err(_) => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            0
        }
    }
}

fn k32_unmap_view_of_file(ops: &dyn SyscallHost, base_addr: u64) -> u64 {
    match ops.unmap_view(base_addr) {
        Ok(()) => 1,
        Err(_) => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            0
        }
    }
}

fn adv_reg_create_key_ex_a(
    ops: &dyn SyscallHost,
    hkey: u64,
    subkey_ptr: u64,
    user_rsp: u64,
) -> u64 {
    use crate::registry::{
        ERROR_INVALID_PARAMETER as REG_EINVAL, ERROR_SUCCESS, REG_CREATED_NEW_KEY,
        REG_OPENED_EXISTING_KEY,
    };
    let Ok(phk_result) = read_user_u64(ops, user_rsp.wrapping_add(0x40)) else {
        return u64::from(REG_EINVAL);
    };
    let Ok(disp_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x48)) else {
        return u64::from(REG_EINVAL);
    };
    if phk_result == 0 {
        return u64::from(REG_EINVAL);
    }
    let mut sub_buf = [0u8; 256];
    let subkey = if subkey_ptr != 0 {
        let Some(slen) = read_user_cstr_256(ops, subkey_ptr, &mut sub_buf) else {
            return u64::from(REG_EINVAL);
        };
        let Ok(s) = core::str::from_utf8(&sub_buf[..slen]) else {
            return u64::from(REG_EINVAL);
        };
        s
    } else {
        ""
    };
    match ops.reg_create_or_open_key(hkey, subkey, true) {
        Ok((new_hkey, created)) => {
            if ops.copy_to_user(phk_result, &new_hkey.to_le_bytes()).is_err() {
                let _ = ops.reg_close_key(new_hkey);
                return u64::from(REG_EINVAL);
            }
            if disp_ptr != 0 {
                let disp = if created {
                    REG_CREATED_NEW_KEY
                } else {
                    REG_OPENED_EXISTING_KEY
                };
                let _ = ops.copy_to_user(disp_ptr, &disp.to_le_bytes());
            }
            u64::from(ERROR_SUCCESS)
        }
        Err(status) => u64::from(status),
    }
}

fn adv_reg_open_key_ex_a(
    ops: &dyn SyscallHost,
    hkey: u64,
    subkey_ptr: u64,
    user_rsp: u64,
) -> u64 {
    use crate::registry::{ERROR_INVALID_PARAMETER as REG_EINVAL, ERROR_SUCCESS};
    let Ok(phk_result) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        return u64::from(REG_EINVAL);
    };
    if phk_result == 0 {
        return u64::from(REG_EINVAL);
    }
    let mut sub_buf = [0u8; 256];
    let subkey = if subkey_ptr != 0 {
        let Some(slen) = read_user_cstr_256(ops, subkey_ptr, &mut sub_buf) else {
            return u64::from(REG_EINVAL);
        };
        let Ok(s) = core::str::from_utf8(&sub_buf[..slen]) else {
            return u64::from(REG_EINVAL);
        };
        s
    } else {
        ""
    };
    match ops.reg_create_or_open_key(hkey, subkey, false) {
        Ok((new_hkey, _)) => {
            if ops.copy_to_user(phk_result, &new_hkey.to_le_bytes()).is_err() {
                let _ = ops.reg_close_key(new_hkey);
                return u64::from(REG_EINVAL);
            }
            u64::from(ERROR_SUCCESS)
        }
        Err(status) => u64::from(status),
    }
}

fn adv_reg_set_value_ex_a(
    ops: &dyn SyscallHost,
    hkey: u64,
    val_name_ptr: u64,
    val_type_raw: u64,
    user_rsp: u64,
) -> u64 {
    use crate::registry::{ERROR_INVALID_PARAMETER as REG_EINVAL, ERROR_SUCCESS};
    let Ok(data_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        return u64::from(REG_EINVAL);
    };
    let Ok(cb_data_u64) = read_user_u64(ops, user_rsp.wrapping_add(0x30)) else {
        return u64::from(REG_EINVAL);
    };
    let cb_data = cb_data_u64 as u32 as usize;
    if cb_data > 512 || (cb_data > 0 && data_ptr == 0) {
        return u64::from(REG_EINVAL);
    }
    let mut name_buf = [0u8; 256];
    let val_name = if val_name_ptr != 0 {
        let Some(nlen) = read_user_cstr_256(ops, val_name_ptr, &mut name_buf) else {
            return u64::from(REG_EINVAL);
        };
        let Ok(s) = core::str::from_utf8(&name_buf[..nlen]) else {
            return u64::from(REG_EINVAL);
        };
        s
    } else {
        ""
    };
    let mut data_buf = [0u8; 512];
    if cb_data > 0 && ops.copy_from_user(&mut data_buf[..cb_data], data_ptr).is_err() {
        return u64::from(REG_EINVAL);
    }
    match ops.reg_set_value(hkey, None, val_name, val_type_raw as u32, &data_buf[..cb_data]) {
        Ok(()) => u64::from(ERROR_SUCCESS),
        Err(status) => u64::from(status),
    }
}

fn adv_reg_query_value_ex_a(
    ops: &dyn SyscallHost,
    hkey: u64,
    val_name_ptr: u64,
    type_ptr: u64,
    user_rsp: u64,
) -> u64 {
    use crate::registry::{
        ERROR_INVALID_PARAMETER as REG_EINVAL, ERROR_MORE_DATA, ERROR_SUCCESS,
    };
    let Ok(data_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x28)) else {
        return u64::from(REG_EINVAL);
    };
    let Ok(cb_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x30)) else {
        return u64::from(REG_EINVAL);
    };
    if data_ptr != 0 && cb_ptr == 0 {
        return u64::from(REG_EINVAL);
    }
    let mut name_buf = [0u8; 256];
    let val_name = if val_name_ptr != 0 {
        let Some(nlen) = read_user_cstr_256(ops, val_name_ptr, &mut name_buf) else {
            return u64::from(REG_EINVAL);
        };
        let Ok(s) = core::str::from_utf8(&name_buf[..nlen]) else {
            return u64::from(REG_EINVAL);
        };
        s
    } else {
        ""
    };

    let mut caller_cap = 0usize;
    if cb_ptr != 0 {
        let mut raw_cb = [0u8; 4];
        if ops.copy_from_user(&mut raw_cb, cb_ptr).is_err() {
            return u64::from(REG_EINVAL);
        }
        caller_cap = u32::from_le_bytes(raw_cb) as usize;
    }

    let mut val_buf = [0u8; 512];
    let (vtype, vlen) = match ops.reg_query_value(hkey, None, val_name, Some(&mut val_buf)) {
        Ok(pair) => pair,
        Err(status) => return u64::from(status),
    };

    if type_ptr != 0 && ops.copy_to_user(type_ptr, &vtype.to_le_bytes()).is_err() {
        return u64::from(REG_EINVAL);
    }
    if cb_ptr != 0 && ops.copy_to_user(cb_ptr, &(vlen as u32).to_le_bytes()).is_err() {
        return u64::from(REG_EINVAL);
    }
    if data_ptr == 0 {
        return u64::from(ERROR_SUCCESS);
    }
    if caller_cap < vlen {
        return u64::from(ERROR_MORE_DATA);
    }
    if vlen > 0 && ops.copy_to_user(data_ptr, &val_buf[..vlen]).is_err() {
        return u64::from(REG_EINVAL);
    }
    u64::from(ERROR_SUCCESS)
}

fn adv_reg_delete_value_a(ops: &dyn SyscallHost, hkey: u64, val_name_ptr: u64) -> u64 {
    use crate::registry::{ERROR_INVALID_PARAMETER as REG_EINVAL, ERROR_SUCCESS};
    let mut name_buf = [0u8; 256];
    let val_name = if val_name_ptr != 0 {
        let Some(nlen) = read_user_cstr_256(ops, val_name_ptr, &mut name_buf) else {
            return u64::from(REG_EINVAL);
        };
        let Ok(s) = core::str::from_utf8(&name_buf[..nlen]) else {
            return u64::from(REG_EINVAL);
        };
        s
    } else {
        ""
    };
    match ops.reg_delete_value(hkey, None, val_name) {
        Ok(()) => u64::from(ERROR_SUCCESS),
        Err(status) => u64::from(status),
    }
}

fn adv_reg_close_key(ops: &dyn SyscallHost, hkey: u64) -> u64 {
    match ops.reg_close_key(hkey) {
        Ok(()) => u64::from(crate::registry::ERROR_SUCCESS),
        Err(status) => u64::from(status),
    }
}

fn k32_virtual_protect(
    ops: &dyn SyscallHost,
    addr: u64,
    size_raw: u64,
    new_prot_raw: u64,
    old_prot_ptr: u64,
) -> u64 {
    const PAGE_NOACCESS: u32 = 0x01;
    const PAGE_EXECUTE: u32 = 0x10;
    const PAGE_EXECUTE_READ: u32 = 0x20;
    const PAGE_EXECUTE_READWRITE: u32 = 0x40;

    if old_prot_ptr == 0 || size_raw == 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let page_base = addr & !0xFFF;
    let end = match addr.checked_add(size_raw) {
        Some(e) => (e + 0xFFF) & !0xFFF,
        None => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        }
    };
    let Ok(aligned_len) = usize::try_from(end.saturating_sub(page_base)) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };

    let prot = (new_prot_raw as u32) & 0xFF;
    let perms = match prot {
        PAGE_NOACCESS => MapPerms {
            read: false,
            write: false,
            exec: false,
        },
        PAGE_READONLY => MapPerms {
            read: true,
            write: false,
            exec: false,
        },
        PAGE_READWRITE | PAGE_WRITECOPY => MapPerms {
            read: true,
            write: true,
            exec: false,
        },
        PAGE_EXECUTE | PAGE_EXECUTE_READ => MapPerms {
            read: true,
            write: false,
            exec: true,
        },
        // Keep W^X discipline: map RWX request to RW for data reloc fixups.
        PAGE_EXECUTE_READWRITE => MapPerms {
            read: true,
            write: true,
            exec: false,
        },
        _ => {
            set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        }
    };

    let old_prot = match ops.query_memory(page_base) {
        Some((_, _, p)) if p.exec => PAGE_EXECUTE_READ,
        Some((_, _, p)) if p.write => PAGE_READWRITE,
        Some((_, _, p)) if p.read => PAGE_READONLY,
        _ => PAGE_READWRITE,
    };

    if ops.protect_memory(page_base, aligned_len, perms).is_err() {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    if ops
        .copy_to_user(old_prot_ptr, &old_prot.to_le_bytes())
        .is_err()
    {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    1
}

fn k32_virtual_query(ops: &dyn SyscallHost, addr: u64, buf_ptr: u64, len_raw: u64) -> u64 {
    const MEM_COMMIT: u32 = 0x1000;
    const MEM_FREE: u32 = 0x10000;
    const MEM_PRIVATE: u32 = 0x20000;
    const PAGE_NOACCESS: u32 = 0x01;
    const PAGE_EXECUTE_READ: u32 = 0x20;

    if buf_ptr == 0 || (len_raw as usize) < size_of::<MemoryBasicInformation64>() {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let page_addr = addr & !0xFFF;
    let mbi = match ops.query_memory(page_addr) {
        Some((base, region_size, perms)) => {
            let prot = if perms.exec {
                PAGE_EXECUTE_READ
            } else if perms.write {
                PAGE_READWRITE
            } else if perms.read {
                PAGE_READONLY
            } else {
                PAGE_NOACCESS
            };
            MemoryBasicInformation64 {
                base_address: base,
                allocation_base: base,
                allocation_protect: prot,
                partition_id: 0,
                _pad0: 0,
                region_size: region_size as u64,
                state: MEM_COMMIT,
                protect: prot,
                region_type: MEM_PRIVATE,
                _pad1: 0,
            }
        }
        None => MemoryBasicInformation64 {
            base_address: page_addr,
            allocation_base: 0,
            allocation_protect: 0,
            partition_id: 0,
            _pad0: 0,
            region_size: 4096,
            state: MEM_FREE,
            protect: PAGE_NOACCESS,
            region_type: 0,
            _pad1: 0,
        },
    };
    // SAFETY: `MemoryBasicInformation64` is `#[repr(C)]` (48 bytes) with all fields initialized.
    let raw = unsafe {
        core::slice::from_raw_parts(
            (&mbi as *const MemoryBasicInformation64) as *const u8,
            size_of::<MemoryBasicInformation64>(),
        )
    };
    if ops.copy_to_user(buf_ptr, raw).is_err() {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    size_of::<MemoryBasicInformation64>() as u64
}

fn k32_get_module_handle_a(ops: &dyn SyscallHost, name_ptr: u64) -> u64 {
    const STUB_BASE: u64 = 0x0000_7FFF_D000_0000;
    if name_ptr == 0 {
        return read_user_u64(ops, PEB_USER_VADDR + 0x10).unwrap_or(0x0000_0002_0000_0000);
    }
    let mut nbuf = [0u8; 256];
    let Some(nlen) = read_user_cstr_256(ops, name_ptr, &mut nbuf) else {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let Ok(name) = core::str::from_utf8(&nbuf[..nlen]) else {
        return 0;
    };
    let base = name.rsplit(['\\', '/']).next().unwrap_or(name);
    if base.eq_ignore_ascii_case("kernel32.dll")
        || base.eq_ignore_ascii_case("kernel32")
        || base.eq_ignore_ascii_case("kernelbase.dll")
        || base.eq_ignore_ascii_case("ntdll.dll")
        || base.eq_ignore_ascii_case("ntdll")
        || base.eq_ignore_ascii_case("advapi32.dll")
        || base.eq_ignore_ascii_case("user32.dll")
        || base.eq_ignore_ascii_case("gdi32.dll")
        || base.eq_ignore_ascii_case("ws2_32.dll")
    {
        return STUB_BASE;
    }
    set_teb_last_error(ops, crate::registry::ERROR_FILE_NOT_FOUND);
    0
}

fn k32_get_proc_address(ops: &dyn SyscallHost, _hmod: u64, proc_name_ptr: u64) -> u64 {
    const STUB_BASE: u64 = 0x0000_7FFF_D000_0000;
    if proc_name_ptr < 0x10000 {
        return 0;
    }
    let mut nbuf = [0u8; 256];
    let Some(nlen) = read_user_cstr_256(ops, proc_name_ptr, &mut nbuf) else {
        return 0;
    };
    let Ok(fn_name) = core::str::from_utf8(&nbuf[..nlen]) else {
        return 0;
    };
    crate::lookup_builtin_export(fn_name, STUB_BASE).unwrap_or(0)
}

fn k32_create_process_a(
    ops: &dyn SyscallHost,
    app_ptr: u64,
    cmdline_ptr: u64,
    user_rsp: u64,
) -> u64 {
    let Ok(cwd_override_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x40)) else {
        return 0;
    };
    let Ok(proc_info_ptr) = read_user_u64(ops, user_rsp.wrapping_add(0x50)) else {
        return 0;
    };
    if proc_info_ptr == 0 || (app_ptr == 0 && cmdline_ptr == 0) {
        return 0;
    }

    let mut cmd_buf = [0u8; 256];
    let cmd_len = if cmdline_ptr != 0 {
        read_user_cstr_256(ops, cmdline_ptr, &mut cmd_buf).unwrap_or(0)
    } else {
        0
    };

    let mut arg_ranges: [(usize, usize); 8] = [(0, 0); 8];
    let mut argc = 0usize;
    let mut i = 0usize;
    while i < cmd_len && argc < 8 {
        while i < cmd_len && (cmd_buf[i] == b' ' || cmd_buf[i] == b'\t') {
            i += 1;
        }
        if i >= cmd_len {
            break;
        }
        if cmd_buf[i] == b'"' {
            i += 1;
            let start = i;
            while i < cmd_len && cmd_buf[i] != b'"' {
                i += 1;
            }
            arg_ranges[argc] = (start, i);
            argc += 1;
            if i < cmd_len {
                i += 1;
            }
        } else {
            let start = i;
            while i < cmd_len && cmd_buf[i] != b' ' && cmd_buf[i] != b'\t' {
                i += 1;
            }
            arg_ranges[argc] = (start, i);
            argc += 1;
        }
    }

    let mut app_raw = [0u8; 256];
    let app_str = if app_ptr != 0 {
        let Some(alen) = read_user_cstr_256(ops, app_ptr, &mut app_raw) else {
            return 0;
        };
        let Ok(s) = core::str::from_utf8(&app_raw[..alen]) else {
            return 0;
        };
        s
    } else if argc > 0 {
        let (s0, e0) = arg_ranges[0];
        let Ok(s) = core::str::from_utf8(&cmd_buf[s0..e0]) else {
            return 0;
        };
        s
    } else {
        return 0;
    };

    let mut cwd_buf = [0u8; 256];
    let cwd_opt = ops
        .get_cwd(&mut cwd_buf)
        .ok()
        .and_then(|n| core::str::from_utf8(&cwd_buf[..n]).ok());

    let mut exe_vfs_buf = [0u8; 264];
    let Ok(exe_vfs) = translate_win_path(app_str, cwd_opt, &mut exe_vfs_buf) else {
        return 0;
    };

    let mut exe_ext_buf = [0u8; 264];
    let final_exe = if ops.stat_path(exe_vfs).is_some() {
        exe_vfs
    } else if !exe_vfs.contains('.')
        && let Ok(with_exe) = copy_parts(&[exe_vfs, ".exe"], &mut exe_ext_buf)
        && ops.stat_path(with_exe).is_some()
    {
        with_exe
    } else {
        exe_vfs
    };

    let mut child_cwd_raw = [0u8; 256];
    let mut child_cwd_vfs_buf = [0u8; 264];
    let child_cwd_opt = if cwd_override_ptr != 0 {
        let Some(clen) = read_user_cstr_256(ops, cwd_override_ptr, &mut child_cwd_raw) else {
            return 0;
        };
        let Ok(cstr) = core::str::from_utf8(&child_cwd_raw[..clen]) else {
            return 0;
        };
        let Ok(cvfs) = translate_win_path(cstr, cwd_opt, &mut child_cwd_vfs_buf) else {
            return 0;
        };
        Some(cvfs)
    } else {
        None
    };

    let mut argv_strs: [&str; 8] = [""; 8];
    if argc == 0 {
        argv_strs[0] = final_exe;
        argc = 1;
    } else {
        argv_strs[0] = final_exe;
        for k in 1..argc {
            let (st, en) = arg_ranges[k];
            let Ok(as_str) = core::str::from_utf8(&cmd_buf[st..en]) else {
                return 0;
            };
            argv_strs[k] = as_str;
        }
    }

    let Ok((child_pid, proc_kh)) = ops.spawn_process(final_exe, &argv_strs[..argc], child_cwd_opt)
    else {
        return 0;
    };
    let thread_kh = ops.dup_handle(proc_kh).unwrap_or(proc_kh);
    let pi = ProcessInformation64 {
        h_process: u64::from(proc_kh) << 2,
        h_thread: u64::from(thread_kh) << 2,
        dw_process_id: child_pid as u32,
        dw_thread_id: child_pid as u32,
    };
    // SAFETY: `ProcessInformation64` is `#[repr(C)]` (24 bytes) with all fields initialized.
    let pi_raw = unsafe {
        core::slice::from_raw_parts(
            (&pi as *const ProcessInformation64) as *const u8,
            size_of::<ProcessInformation64>(),
        )
    };
    if ops.copy_to_user(proc_info_ptr, pi_raw).is_err() {
        let _ = ops.close_handle(proc_kh);
        if thread_kh != proc_kh {
            let _ = ops.close_handle(thread_kh);
        }
        return 0;
    }
    1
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
fn k32_get_exit_code_process(ops: &dyn SyscallHost, hproc_raw: u64, out_ptr: u64) -> u64 {
    const STILL_ACTIVE: u32 = 259;
    if out_ptr == 0 {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let Ok(kh) = translate_win_handle(hproc_raw) else {
        set_teb_last_error(ops, ERROR_INVALID_HANDLE);
        return 0;
    };
    let code = match ops.get_process_exit_code(kh) {
        Ok(Some(c)) => c,
        Ok(None) => STILL_ACTIVE,
        Err(_) => {
            set_teb_last_error(ops, ERROR_INVALID_HANDLE);
            return 0;
        }
    };
    if ops.copy_to_user(out_ptr, &code.to_le_bytes()).is_err() {
        set_teb_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    1
}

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
        SSN_WS_LISTEN => ws_listen(ops, r10, rdx),
        SSN_WS_ACCEPT => ws_accept(ops, r10, rdx, r8),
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
        SSN_K32_GET_ENV_VAR_A => k32_get_environment_variable_a(ops, r10, rdx, r8),
        SSN_K32_GET_FILE_ATTR_A => k32_get_file_attributes_a(ops, r10),
        SSN_K32_REMOVE_DIR_A => k32_remove_directory_a(ops, r10),
        SSN_K32_FIND_FIRST_FILE_A => k32_find_first_file_a(ops, r10, rdx),
        SSN_K32_FIND_NEXT_FILE_A => k32_find_next_file_a(ops, r10, rdx),
        SSN_K32_FIND_CLOSE => k32_find_close(ops, r10),
        SSN_K32_WAIT_FOR_SINGLE_OBJECT => k32_wait_for_single_object(ops, r10, rdx),
        SSN_K32_CREATE_PROCESS_A => k32_create_process_a(ops, r10, rdx, user_rsp),
        SSN_K32_CREATE_PIPE => k32_create_pipe(ops, r10, rdx, r9),
        SSN_K32_CREATE_EVENT_A => k32_create_event_a(ops, rdx, r8, r9),
        SSN_K32_SET_EVENT => k32_set_or_reset_event(ops, r10, true),
        SSN_K32_RESET_EVENT => k32_set_or_reset_event(ops, r10, false),
        SSN_K32_CREATE_THREAD => k32_create_thread(ops, rdx, r8, r9, user_rsp),
        SSN_K32_EXIT_THREAD => ops.exit_thread(r10 as u32 as i32),
        SSN_K32_CREATE_FILE_MAPPING_A => k32_create_file_mapping_a(ops, r10, r8, r9, user_rsp),
        SSN_K32_MAP_VIEW_OF_FILE => k32_map_view_of_file(ops, r10, rdx, r8, r9, user_rsp),
        SSN_K32_FLUSH_VIEW_OF_FILE => k32_flush_view_of_file(ops, r10, rdx),
        SSN_K32_UNMAP_VIEW_OF_FILE => k32_unmap_view_of_file(ops, r10),
        SSN_ADV_REG_CREATE_KEY_EX_A => adv_reg_create_key_ex_a(ops, r10, rdx, user_rsp),
        SSN_ADV_REG_OPEN_KEY_EX_A => adv_reg_open_key_ex_a(ops, r10, rdx, user_rsp),
        SSN_ADV_REG_SET_VALUE_EX_A => adv_reg_set_value_ex_a(ops, r10, rdx, r9, user_rsp),
        SSN_ADV_REG_QUERY_VALUE_EX_A => adv_reg_query_value_ex_a(ops, r10, rdx, r9, user_rsp),
        SSN_ADV_REG_DELETE_VALUE_A => adv_reg_delete_value_a(ops, r10, rdx),
        SSN_ADV_REG_CLOSE_KEY => adv_reg_close_key(ops, r10),
        SSN_K32_VIRTUAL_PROTECT => k32_virtual_protect(ops, r10, rdx, r8, r9),
        SSN_K32_VIRTUAL_QUERY => k32_virtual_query(ops, r10, rdx, r8),
        SSN_K32_GET_MODULE_HANDLE_A | SSN_K32_LOAD_LIBRARY_A => k32_get_module_handle_a(ops, r10),
        SSN_K32_GET_PROC_ADDRESS => k32_get_proc_address(ops, r10, rdx),
        SSN_K32_GET_EXIT_CODE_PROCESS => k32_get_exit_code_process(ops, r10, rdx),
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
        SSN_WIN32K_SET_TEXT_COLOR => win32k_set_dc_color(ops, r10, rdx, PEB_GDI_TEXT_COLOR_OFF),
        SSN_WIN32K_SET_BK_COLOR => win32k_set_dc_color(ops, r10, rdx, PEB_GDI_BK_COLOR_OFF),
        SSN_WIN32K_SET_BK_MODE => win32k_set_bk_mode(ops, r10, rdx),
        SSN_WIN32K_TEXT_OUT_A => win32k_text_out_a(ops, r10, rdx, r8, r9, user_rsp),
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
