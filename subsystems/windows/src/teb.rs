use core::mem::{offset_of, size_of};

use crate::HostError;

/// Minimal verified `PEB64` prefix (`wine/include/winternl.h` lines 948-968).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Peb64 {
    pub inherited_address_space: u8,
    pub read_image_file_exec_options: u8,
    pub being_debugged: u8,
    pub bit_field: u8,
    pub _pad0: u32,
    pub mutant: u64,
    pub image_base_address: u64, // 0x0010
    pub ldr_data: u64,           // 0x0018
    pub process_parameters: u64, // 0x0020
    pub sub_system_data: u64,    // 0x0028
    pub process_heap: u64,       // 0x0030
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NtTib64 {
    pub exception_list: u64, // 0x0000
    pub stack_base: u64,     // 0x0008
    pub stack_limit: u64,    // 0x0010
    pub sub_system_tib: u64, // 0x0018
    pub fiber_data: u64,     // 0x0020
    pub arbitrary_user: u64, // 0x0028
    pub self_ptr: u64,       // 0x0030 (`gs:[0x30]`)
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ClientId64 {
    pub unique_process: u64,
    pub unique_thread: u64,
}

/// Minimal verified `TEB64` prefix (`wine/include/winternl.h` lines 1182-1195).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Teb64 {
    pub tib: NtTib64,                      // 0x0000
    pub environment_pointer: u64,          // 0x0038
    pub client_id: ClientId64,             // 0x0040
    pub active_rpc_handle: u64,            // 0x0050
    pub thread_local_storage_ptr: u64,     // 0x0058
    pub peb: u64,                          // 0x0060 (`gs:[0x60]`)
    pub last_error_value: u32,             // 0x0068
    pub count_of_owned_crit_sections: u32, // 0x006C
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct UnicodeString64 {
    pub length: u16,
    pub maximum_length: u16,
    pub _pad: u32,
    pub buffer: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CurDir64 {
    pub dos_path: UnicodeString64,
    pub handle: u64,
}

/// Minimal verified `RTL_USER_PROCESS_PARAMETERS` (`wine/include/winternl.h` lines 167-183).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RtlUserProcessParameters64 {
    pub allocation_size: u32,             // 0x00
    pub size: u32,                        // 0x04
    pub flags: u32,                       // 0x08
    pub debug_flags: u32,                 // 0x0C
    pub console_handle: u64,              // 0x10
    pub console_flags: u32,               // 0x18
    pub _pad0: u32,                       // 0x1C
    pub h_std_input: u64,                 // 0x20
    pub h_std_output: u64,                // 0x28
    pub h_std_error: u64,                 // 0x30
    pub current_directory: CurDir64,      // 0x38..0x50
    pub dll_path: UnicodeString64,        // 0x50..0x60
    pub image_path_name: UnicodeString64, // 0x60..0x70
    pub command_line: UnicodeString64,    // 0x70..0x80
    pub environment: u64,                 // 0x80..0x88 (`PWSTR Environment`)
}

const _: () = assert!(offset_of!(RtlUserProcessParameters64, h_std_output) == 0x28);
const _: () = assert!(offset_of!(RtlUserProcessParameters64, command_line) == 0x70);
const _: () = assert!(offset_of!(RtlUserProcessParameters64, environment) == 0x80);

const _: () = assert!(offset_of!(Peb64, image_base_address) == 0x10);
const _: () = assert!(offset_of!(Peb64, ldr_data) == 0x18);
const _: () = assert!(offset_of!(Peb64, process_parameters) == 0x20);
const _: () = assert!(offset_of!(Peb64, process_heap) == 0x30);

const _: () = assert!(offset_of!(NtTib64, stack_base) == 0x08);
const _: () = assert!(offset_of!(NtTib64, stack_limit) == 0x10);
const _: () = assert!(offset_of!(NtTib64, self_ptr) == 0x30);
const _: () = assert!(offset_of!(Teb64, client_id) == 0x40);
const _: () = assert!(offset_of!(Teb64, peb) == 0x60);
const _: () = assert!(offset_of!(Teb64, last_error_value) == 0x68);

/// Offset inside the 4 KiB user `TEB64` page reserved for the module TLS pointer
/// array (`TEB.ThreadLocalStoragePointer`, `gs:[0x58]`), supporting up to 32 modules.
pub const TEB_TLS_ARRAY_OFFSET: usize = 0x0F00;

/// Sets `TEB.ThreadLocalStoragePointer` (`gs:[0x58]`) to `teb_vaddr + TEB_TLS_ARRAY_OFFSET`
/// and populates module TLS index `0` with `tls_block_vaddr`.
pub fn set_teb_tls_slot0(
    teb_page: &mut [u8],
    teb_vaddr: u64,
    tls_block_vaddr: u64,
) -> Result<(), HostError> {
    if teb_page.len() < TEB_TLS_ARRAY_OFFSET + 8 {
        return Err(HostError::InvalidArgument);
    }
    let array_va = teb_vaddr + TEB_TLS_ARRAY_OFFSET as u64;
    teb_page[0x58..0x60].copy_from_slice(&array_va.to_le_bytes());
    teb_page[TEB_TLS_ARRAY_OFFSET..TEB_TLS_ARRAY_OFFSET + 8]
        .copy_from_slice(&tls_block_vaddr.to_le_bytes());
    Ok(())
}

const DEFAULT_WIN_ENV: [&str; 8] = [
    "PATH=C:\\Windows\\System32;Z:\\bin",
    "SYSTEMROOT=C:\\Windows",
    "WINDIR=C:\\Windows",
    "PROGRAMFILES=C:\\Program Files",
    "USERPROFILE=C:\\Users\\roket",
    "APPDATA=C:\\Users\\roket\\AppData\\Roaming",
    "LOCALAPPDATA=C:\\Users\\roket\\AppData\\Local",
    "TEMP=C:\\Temp",
];

fn append_utf16_env_entry(peb_page: &mut [u8], cursor: &mut usize, limit: usize, entry: &str) {
    if entry.is_empty() || !entry.contains('=') {
        return;
    }
    let needed_bytes = (entry.len() + 1) * 2;
    if *cursor + needed_bytes + 2 > limit {
        return;
    }
    for b in entry.bytes() {
        peb_page[*cursor] = b;
        peb_page[*cursor + 1] = 0;
        *cursor += 2;
    }
    peb_page[*cursor] = 0;
    peb_page[*cursor + 1] = 0;
    *cursor += 2;
}

pub fn init_teb_peb(
    peb_page: &mut [u8],
    teb_page: &mut [u8],
    peb_vaddr: u64,
    teb_vaddr: u64,
    image_base: u64,
    stack_base: u64,
    stack_limit: u64,
    pid: u64,
    tid: u64,
    command_line: &str,
    extra_env: &[&str],
) -> Result<(), HostError> {
    const PARAMS_OFFSET: usize = 0x200;
    const CMDLINE_OFFSET: usize = 0x300;
    const ENV_OFFSET: usize = 0x600;
    const ENV_LIMIT: usize = 0xFE0;
    const MAX_CMD_CHARS: usize = 255;

    if peb_page.len() < 4096 || teb_page.len() < size_of::<Teb64>() {
        return Err(HostError::InvalidArgument);
    }

    let cmd_chars = command_line.bytes().take(MAX_CMD_CHARS).count();
    for (i, b) in command_line.bytes().take(MAX_CMD_CHARS).enumerate() {
        let off = CMDLINE_OFFSET + i * 2;
        peb_page[off] = b;
        peb_page[off + 1] = 0;
    }
    let nul_off = CMDLINE_OFFSET + cmd_chars * 2;
    peb_page[nul_off] = 0;
    peb_page[nul_off + 1] = 0;

    // Populate UTF-16LE double-NUL-terminated environment block: caller overrides first, then defaults.
    let mut env_cursor = ENV_OFFSET;
    for &e in extra_env {
        append_utf16_env_entry(peb_page, &mut env_cursor, ENV_LIMIT, e);
    }
    for &def in &DEFAULT_WIN_ENV {
        append_utf16_env_entry(peb_page, &mut env_cursor, ENV_LIMIT, def);
    }
    peb_page[env_cursor] = 0;
    peb_page[env_cursor + 1] = 0;

    // Per-process GDI screen DC attributes (`[peb+0x1D0..0x1DC]`):
    //   0x1D0: text_color = 0x00000000 (black)
    //   0x1D4: bk_color   = 0x00FFFFFF (white)
    //   0x1D8: bk_mode    = 2 (OPAQUE)
    peb_page[0x1D0..0x1D4].copy_from_slice(&0x0000_0000u32.to_le_bytes());
    peb_page[0x1D4..0x1D8].copy_from_slice(&0x00FF_FFFFu32.to_le_bytes());
    peb_page[0x1D8..0x1DC].copy_from_slice(&2u32.to_le_bytes());

    let params_vaddr = peb_vaddr + PARAMS_OFFSET as u64;
    let cmdline_vaddr = peb_vaddr + CMDLINE_OFFSET as u64;
    let env_vaddr = peb_vaddr + ENV_OFFSET as u64;
    let zero_us = UnicodeString64 {
        length: 0,
        maximum_length: 0,
        _pad: 0,
        buffer: 0,
    };

    let params = RtlUserProcessParameters64 {
        allocation_size: size_of::<RtlUserProcessParameters64>() as u32,
        size: size_of::<RtlUserProcessParameters64>() as u32,
        flags: 1,
        debug_flags: 0,
        console_handle: 0,
        console_flags: 0,
        _pad0: 0,
        h_std_input: 0,
        h_std_output: 0x4,
        h_std_error: 0x8,
        current_directory: CurDir64 {
            dos_path: zero_us,
            handle: 0,
        },
        dll_path: zero_us,
        image_path_name: zero_us,
        command_line: UnicodeString64 {
            length: (cmd_chars * 2) as u16,
            maximum_length: ((cmd_chars + 1) * 2) as u16,
            _pad: 0,
            buffer: cmdline_vaddr,
        },
        environment: env_vaddr,
    };

    let peb = Peb64 {
        inherited_address_space: 0,
        read_image_file_exec_options: 0,
        being_debugged: 0,
        bit_field: 0,
        _pad0: 0,
        mutant: u64::MAX,
        image_base_address: image_base,
        ldr_data: 0,
        process_parameters: params_vaddr,
        sub_system_data: 0,
        process_heap: 0x0001_0000,
    };

    let teb = Teb64 {
        tib: NtTib64 {
            exception_list: u64::MAX,
            stack_base,
            stack_limit,
            sub_system_tib: 0,
            fiber_data: 0,
            arbitrary_user: 0,
            self_ptr: teb_vaddr,
        },
        environment_pointer: 0,
        client_id: ClientId64 {
            unique_process: pid,
            unique_thread: tid,
        },
        active_rpc_handle: 0,
        thread_local_storage_ptr: if teb_page.len() >= TEB_TLS_ARRAY_OFFSET + 8 {
            teb_vaddr + TEB_TLS_ARRAY_OFFSET as u64
        } else {
            0
        },
        peb: peb_vaddr,
        last_error_value: 0,
        count_of_owned_crit_sections: 0,
    };

    // SAFETY: `Peb64`, `RtlUserProcessParameters64`, and `Teb64` are `#[repr(C)]`
    // plain data structs and both 4 KiB slices were bounds-checked above.
    unsafe {
        core::ptr::write_unaligned(peb_page.as_mut_ptr() as *mut Peb64, peb);
        core::ptr::write_unaligned(
            peb_page.as_mut_ptr().add(PARAMS_OFFSET) as *mut RtlUserProcessParameters64,
            params,
        );
        core::ptr::write_unaligned(teb_page.as_mut_ptr() as *mut Teb64, teb);
    }

    Ok(())
}

/// Initializes a dedicated 4 KiB `TEB64` page for a newly created worker thread
/// pointing to the process's shared `peb_vaddr`.
pub fn init_thread_teb(
    teb_page: &mut [u8],
    peb_vaddr: u64,
    teb_vaddr: u64,
    stack_base: u64,
    stack_limit: u64,
    pid: u64,
    tid: u64,
) -> Result<(), HostError> {
    if teb_page.len() < size_of::<Teb64>() {
        return Err(HostError::InvalidArgument);
    }
    let teb = Teb64 {
        tib: NtTib64 {
            exception_list: u64::MAX,
            stack_base,
            stack_limit,
            sub_system_tib: 0,
            fiber_data: 0,
            arbitrary_user: 0,
            self_ptr: teb_vaddr,
        },
        environment_pointer: 0,
        client_id: ClientId64 {
            unique_process: pid,
            unique_thread: tid,
        },
        active_rpc_handle: 0,
        thread_local_storage_ptr: if teb_page.len() >= TEB_TLS_ARRAY_OFFSET + 8 {
            teb_vaddr + TEB_TLS_ARRAY_OFFSET as u64
        } else {
            0
        },
        peb: peb_vaddr,
        last_error_value: 0,
        count_of_owned_crit_sections: 0,
    };
    // SAFETY: `Teb64` is `#[repr(C)]` plain data and `teb_page` was bounds-checked above.
    unsafe {
        core::ptr::write_unaligned(teb_page.as_mut_ptr() as *mut Teb64, teb);
    }
    Ok(())
}
