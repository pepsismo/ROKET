#![no_std]

mod ntstatus;
mod pe32plus;
pub mod registry;
mod syscall;
mod teb;
mod window;

pub const PERSONALITY_ID: u8 = 3;

/// Neutral error codes exchanged at the boundary between `kernel/` and `subsystems/windows/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostError {
    NotFound,
    AlreadyExists,
    Busy,
    BadHandle,
    OutOfMemory,
    PermissionDenied,
    BadAddress,
    InvalidArgument,
    BrokenPipe,
    TimedOut,
    NotSupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeekWhence {
    Start(u64),
    Current(i64),
    End(i64),
}

/// Neutral segment descriptor returned by the PE32+ loader to `kernel/`.
#[derive(Debug, Clone, Copy)]
pub struct BinarySegment<'a> {
    pub vaddr: u64,
    pub memsz: u64,
    pub data: &'a [u8],
    pub readable: bool,
    pub writable: bool,
    pub executable: bool,
}

/// Neutral loaded-image metadata returned to `kernel/`.
#[derive(Debug)]
pub struct BinaryImage<'a> {
    pub entry_ip: u64,
    pub preferred_base: u64,
    pub image_base: u64,
    pub export_dir: (u32, u32),
    pub reloc_dir: (u32, u32),
    pub import_dir: (u32, u32),
    pub tls_dir: (u32, u32),
    pub segment_count: usize,
    segments: [Option<BinarySegment<'a>>; pe32plus::MAX_SECTIONS],
}

impl<'a> BinaryImage<'a> {
    pub fn segments(&self) -> impl Iterator<Item = &BinarySegment<'a>> {
        self.segments[..self.segment_count]
            .iter()
            .filter_map(|opt| opt.as_ref())
    }
}

/// Neutral memory protection request passed from `subsystems/windows/` to `kernel/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapPerms {
    pub read: bool,
    pub write: bool,
    pub exec: bool,
}

/// Neutral datagram socket flavour requested by the personality.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocketKind {
    Udp,
    Icmp,
    Tcp,
}

/// Neutral host operations provided by `kernel/` to the Windows personality dispatcher.
pub trait SyscallHost {
    fn socket_create(&self, kind: SocketKind) -> Result<u32, HostError>;
    fn socket_bind(&self, handle: u32, port: u16) -> Result<(), HostError>;
    fn socket_connect(&self, handle: u32, ip: [u8; 4], port: u16) -> Result<(), HostError>;
    fn socket_send_to(
        &self,
        handle: u32,
        ip: [u8; 4],
        port: u16,
        data: &[u8],
    ) -> Result<usize, HostError>;
    fn socket_recv_from(
        &self,
        handle: u32,
        buf: &mut [u8],
    ) -> Result<(usize, [u8; 4], u16), HostError>;
    fn socket_listen(&self, _handle: u32, _backlog: usize) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn socket_accept(&self, _handle: u32) -> Result<(u32, [u8; 4], u16), HostError> {
        Err(HostError::NotSupported)
    }
    fn poll_handle(&self, _handle: u32) -> Result<(bool, bool), HostError> {
        Err(HostError::NotSupported)
    }
    fn copy_from_user(&self, dst: &mut [u8], user_src: u64) -> Result<(), HostError>;
    fn copy_to_user(&self, user_dst: u64, src: &[u8]) -> Result<(), HostError>;
    fn open_file(&self, path: &str, create: bool, truncate: bool, writable: bool)
        -> Result<u32, HostError>;
    fn open_dir(&self, path: &str) -> Result<u32, HostError>;
    fn next_dir_entry(
        &self,
        handle: u32,
        name_buf: &mut [u8],
    ) -> Result<Option<(usize, bool)>, HostError>;
    fn stat_path(&self, path: &str) -> Option<(bool, u64)>;
    fn create_dir(&self, path: &str) -> Result<(), HostError>;
    fn remove_path(&self, path: &str) -> Result<(), HostError>;
    fn remove_dir(&self, path: &str) -> Result<(), HostError>;
    fn rename_path(&self, old_path: &str, new_path: &str, replace: bool) -> Result<(), HostError>;
    fn get_cwd(&self, buf: &mut [u8]) -> Result<usize, HostError>;
    fn set_cwd(&self, path: &str) -> Result<(), HostError>;
    fn read_handle(&self, handle: u32, buf: &mut [u8]) -> Result<usize, HostError>;
    fn write_handle(&self, handle: u32, data: &[u8]) -> Result<usize, HostError>;
    fn seek_handle(&self, handle: u32, whence: SeekWhence) -> Result<u64, HostError>;
    fn truncate_handle(&self, handle: u32, new_len: u64) -> Result<(), HostError>;
    fn dup_handle(&self, handle: u32) -> Result<u32, HostError>;
    fn is_pipe_handle(&self, handle: u32) -> bool;
    fn create_pipe(&self, capacity: usize) -> Result<(u32, u32), HostError>;
    fn create_event(
        &self,
        manual_reset: bool,
        initial: bool,
        name: Option<&str>,
    ) -> Result<(u32, bool), HostError>;
    fn set_event(&self, handle: u32, signaled: bool) -> Result<(), HostError>;
    fn close_handle(&self, handle: u32) -> Result<(), HostError>;
    fn spawn_process(
        &self,
        path: &str,
        argv: &[&str],
        cwd: Option<&str>,
    ) -> Result<(u64, u32), HostError>;
    fn spawn_thread(
        &self,
        stack_size: usize,
        start_addr: u64,
        param: u64,
    ) -> Result<(u64, u32), HostError>;
    fn wait_handle(&self, handle: u32, timeout_ns: Option<u64>) -> Result<(), HostError>;
    fn get_process_exit_code(&self, _handle: u32) -> Result<Option<u32>, HostError> {
        Err(HostError::NotSupported)
    }
    fn load_library(&self, _name: &str) -> Result<u64, HostError> {
        Err(HostError::NotSupported)
    }
    fn find_loaded_module(&self, _name: &str) -> Option<u64> {
        None
    }
    fn resolve_module_proc(
        &self,
        _hmodule: u64,
        _name: Option<&str>,
        _ordinal: u16,
    ) -> Option<u64> {
        None
    }
    fn get_module_path(&self, _hmodule: u64, _buf: &mut [u8]) -> Result<usize, HostError> {
        Err(HostError::NotSupported)
    }
    fn console_get_mode(&self, _handle: u32) -> Result<(bool, bool), HostError> {
        Err(HostError::NotSupported)
    }
    fn console_set_mode(&self, _handle: u32, _raw: bool, _echo: bool) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn console_get_size(&self, _handle: u32) -> Result<(u16, u16), HostError> {
        Err(HostError::NotSupported)
    }
    fn create_section(
        &self,
        file_handle: Option<u32>,
        max_size: usize,
        writable: bool,
        name: Option<&str>,
    ) -> Result<(u32, bool), HostError>;
    fn map_section_view(
        &self,
        section_handle: u32,
        offset: u64,
        len: usize,
        perms: MapPerms,
        copy_on_write: bool,
    ) -> Result<u64, HostError>;
    fn flush_view(&self, addr: u64, len: usize) -> Result<(), HostError>;
    fn unmap_view(&self, base_addr: u64) -> Result<(), HostError>;
    fn protect_memory(&self, addr: u64, len: usize, perms: MapPerms) -> Result<(), HostError>;
    fn query_memory(&self, addr: u64) -> Option<(u64, usize, MapPerms)>;
    fn reg_create_or_open_key(
        &self,
        hkey: u64,
        subkey: &str,
        create: bool,
    ) -> Result<(u64, bool), u32>;
    fn reg_set_value(
        &self,
        hkey: u64,
        subkey_opt: Option<&str>,
        value_name: &str,
        val_type: u32,
        data: &[u8],
    ) -> Result<(), u32>;
    fn reg_query_value(
        &self,
        hkey: u64,
        subkey_opt: Option<&str>,
        value_name: &str,
        out_buf: Option<&mut [u8]>,
    ) -> Result<(u32, usize), u32>;
    fn reg_delete_value(
        &self,
        hkey: u64,
        subkey_opt: Option<&str>,
        value_name: &str,
    ) -> Result<(), u32>;
    fn reg_close_key(&self, hkey: u64) -> Result<(), u32>;
    fn reserve_memory(&self, hint: Option<u64>, len: usize, perms: MapPerms) -> Result<u64, HostError>;
    fn commit_memory(&self, addr: u64, len: usize) -> Result<(), HostError>;
    fn free_memory(&self, addr: u64, len: usize) -> Result<(), HostError>;
    fn sleep_ns(&self, ns: u64);
    fn monotonic_ms(&self) -> u64;
    fn draw_rect(&self, x: u32, y: u32, w: u32, h: u32, rgb: u32) -> Result<(), HostError>;
    fn draw_text(
        &self,
        _x: u32,
        _y: u32,
        _text: &[u8],
        _fg_rgb: u32,
        _bg_rgb: Option<u32>,
    ) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn current_teb_base(&self) -> u64 {
        0x0000_7FFF_E000_1000
    }
    fn current_pid(&self) -> u64 {
        1
    }
    fn poll_pointer_state(&self) -> (i32, i32, u8) {
        (320, 180, 0)
    }
    fn fb_blit_rect(
        &self,
        _x: u32,
        _y: u32,
        _w: u32,
        _h: u32,
        _pixels: &[u32],
    ) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn fb_flush_lines(&self, _y: u32, _h: u32) {}
    fn create_window_surface(
        &self,
        _x: i32,
        _y: i32,
        _w: u32,
        _h: u32,
        _bg_rgb: u32,
        _title: &[u8],
    ) -> Result<u32, HostError> {
        Err(HostError::NotSupported)
    }
    fn destroy_window_surface(&self, _surface_id: u32) {}
    fn surface_fill_rect(
        &self,
        _surface_id: u32,
        _x: i32,
        _y: i32,
        _w: i32,
        _h: i32,
        _rgb: u32,
    ) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn surface_draw_text(
        &self,
        _surface_id: u32,
        _x: i32,
        _y: i32,
        _text: &[u8],
        _fg: u32,
        _bg: Option<u32>,
    ) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn surface_put_pixel(
        &self,
        _surface_id: u32,
        _x: i32,
        _y: i32,
        _rgb: u32,
    ) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn surface_draw_line(
        &self,
        _surface_id: u32,
        _x0: i32,
        _y0: i32,
        _x1: i32,
        _y1: i32,
        _rgb: u32,
    ) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn surface_blit_rect(
        &self,
        _surface_id: u32,
        _x: i32,
        _y: i32,
        _w: u32,
        _h: u32,
        _pixels: &[u32],
    ) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn take_surface_close_request(&self, _surface_id: u32) -> bool {
        false
    }
    fn exit_thread(&self, status: i32) -> !;
    fn exit_process(&self, status: i32) -> !;
}

/// Returns `true` if `image` starts with the PE/MZ magic handled by this personality.
pub fn matches_magic(image: &[u8]) -> bool {
    pe32plus::is_pe_magic(image)
}

/// Neutral memory read/write interface over a newly mapped user address space,
/// used by the PE32+ loader to apply base relocations and patch the IAT.
pub trait ImageMemory {
    fn read_bytes(&self, vaddr: u64, dst: &mut [u8]) -> Result<(), HostError>;
    fn write_u64(&mut self, vaddr: u64, val: u64) -> Result<(), HostError>;

    fn read_u64(&self, vaddr: u64) -> Result<u64, HostError> {
        let mut raw = [0u8; 8];
        self.read_bytes(vaddr, &mut raw)?;
        Ok(u64::from_le_bytes(raw))
    }
}

/// Parses and validates a PE32+ image into neutral load segments, optionally
/// relocating the target virtual base to `load_base_override`.
pub fn parse_binary_at<'a>(
    image: &'a [u8],
    load_base_override: Option<u64>,
) -> Result<BinaryImage<'a>, HostError> {
    pe32plus::parse_pe32plus(image, load_base_override)
}

/// Applies PE32+ base relocations (`DataDirectory[5]`) if the image was loaded
/// at a different base than `preferred_base`.
pub fn apply_relocations(
    parsed: &BinaryImage<'_>,
    mem: &mut dyn ImageMemory,
) -> Result<usize, HostError> {
    pe32plus::apply_base_relocations(parsed, mem)
}

/// Populates a 4 KiB Ring 3 RX page with Win64 `ntdll.dll` syscall stubs.
pub fn build_ntdll_stub_page(page: &mut [u8]) -> Result<(), HostError> {
    pe32plus::build_ntdll_stubs(page)
}

/// Resolves the PE32+ Import Address Table (`DataDirectory[1]`) against the
/// Ring 3 `ntdll.dll` stub page mapped at `stub_page_vaddr`.
pub fn resolve_imports(
    parsed: &BinaryImage<'_>,
    mem: &mut dyn ImageMemory,
    stub_page_vaddr: u64,
) -> Result<usize, HostError> {
    pe32plus::resolve_iat_with_loader(parsed, mem, stub_page_vaddr, |_, _| {
        Err(HostError::NotSupported)
    })
}

/// Resolves the PE32+ IAT against both built-in system DLL stubs and real
/// external PE32+ `.dll` images loaded on demand via `load_dll(dll_name, mem) -> (dll_base, export_dir)`.
pub fn resolve_imports_with_dlls<F>(
    parsed: &BinaryImage<'_>,
    mem: &mut dyn ImageMemory,
    stub_page_vaddr: u64,
    load_dll: F,
) -> Result<usize, HostError>
where
    F: FnMut(&str, &mut dyn ImageMemory) -> Result<(u64, (u32, u32)), HostError>,
{
    pe32plus::resolve_iat_with_loader(parsed, mem, stub_page_vaddr, load_dll)
}

/// Populates the user-mode PEB (including `RTL_USER_PROCESS_PARAMETERS.CommandLine`)
/// and TEB 4 KiB pages for a newly created thread.
pub fn init_runtime_blocks(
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
    teb::init_teb_peb(
        peb_page,
        teb_page,
        peb_vaddr,
        teb_vaddr,
        image_base,
        stack_base,
        stack_limit,
        pid,
        tid,
        command_line,
        extra_env,
    )
}

pub use pe32plus::{
    NTDLL_THREAD_START_OFFSET, TlsTemplateInfo, lookup_builtin_export, read_tls_directory,
    resolve_dll_export_by_name, resolve_dll_export_by_ordinal,
};
pub use teb::{TEB_TLS_ARRAY_OFFSET, init_thread_teb, set_teb_tls_slot0};

/// Dispatches an NT x64 syscall (`RAX` = SSN, `R10, RDX, R8, R9` + `user_rsp + 0x28..`).
pub fn dispatch_syscall(
    ops: &dyn SyscallHost,
    ssn: u64,
    r10: u64,
    rdx: u64,
    r8: u64,
    r9: u64,
    user_rsp: u64,
) -> u64 {
    u64::from(syscall::dispatch64(ops, ssn, r10, rdx, r8, r9, user_rsp))
}
