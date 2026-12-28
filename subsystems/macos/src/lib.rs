#![no_std]

pub mod macho64;
pub mod syscall;

pub const PERSONALITY_ID: u8 = 4;
pub const MAX_LOAD_SEGMENTS: usize = 16;
pub const MAX_LOAD_DYLIBS: usize = 4;
pub const MAX_GOT_SECTIONS: usize = 4;

/// Neutral error codes returned by the kernel host to the macOS personality.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostError {
    BadHandle,
    BadAddress,
    InvalidArgument,
    PermissionDenied,
    NotFound,
    AlreadyExists,
    IsDirectory,
    NotDirectory,
    CrossDevice,
    WouldBlock,
    OutOfMemory,
    NotSupported,
    IoError,
    BrokenPipe,
    TimedOut,
    Busy,
}

/// Neutral memory protection flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapPerms {
    pub read: bool,
    pub write: bool,
    pub exec: bool,
}

/// Neutral file open flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenFlags {
    pub read: bool,
    pub write: bool,
    pub create: bool,
    pub truncate: bool,
    pub cloexec: bool,
    pub nonblock: bool,
    pub append: bool,
}

/// Neutral open-file-description flags queried by `fcntl(F_GETFL)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandleFlags {
    pub readable: bool,
    pub writable: bool,
    pub nonblock: bool,
    pub append: bool,
}

/// A parsed loadable Mach-O 64-bit segment ready for the kernel loader.
#[derive(Debug, Clone, Copy)]
pub struct LoadSegment<'a> {
    pub vaddr: u64,
    pub mem_size: u64,
    pub file_data: &'a [u8],
    pub perms: MapPerms,
}

/// Non-lazy symbol pointer section (`S_NON_LAZY_SYMBOL_POINTERS` / `__DATA,__got`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GotSection {
    pub vaddr: u64,
    pub size: u64,
    pub indirect_index: u32,
}

/// Parsed `LC_SYMTAB` + `LC_DYSYMTAB` file offsets for symbol export/import resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SymtabRegion {
    pub symoff: u32,
    pub nsyms: u32,
    pub stroff: u32,
    pub strsize: u32,
    pub indirectsymoff: u32,
    pub nindirectsyms: u32,
}

/// Result of parsing a Mach-O 64-bit binary (`MH_EXECUTE` or `MH_DYLIB`).
pub struct BinaryImage<'a> {
    pub entry_ip: u64,
    pub load_bias: u64,
    pub is_dylib: bool,
    pub segments: [Option<LoadSegment<'a>>; MAX_LOAD_SEGMENTS],
    pub segment_count: usize,
    pub dylib_paths: [Option<&'a str>; MAX_LOAD_DYLIBS],
    pub dylib_count: usize,
    pub got_sections: [Option<GotSection>; MAX_GOT_SECTIONS],
    pub got_count: usize,
    pub symtab: Option<SymtabRegion>,
}

impl<'a> BinaryImage<'a> {
    pub fn iter_segments(&self) -> impl Iterator<Item = &LoadSegment<'a>> {
        self.segments[..self.segment_count]
            .iter()
            .filter_map(|s| s.as_ref())
    }

    pub fn iter_dylibs(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.dylib_paths[..self.dylib_count]
            .iter()
            .filter_map(|d| *d)
    }
}

/// Neutral handle metadata returned by `kernel/` to `roket-macos`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandleKind {
    File,
    Directory,
    Console,
    Pipe,
    Socket,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandleStat {
    pub kind: HandleKind,
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeekWhence {
    Start(u64),
    Current(i64),
    End(i64),
}

/// Darwin `x86_64` syscall result: `is_error = true` sets `RFLAGS.CF = 1` with positive `errno`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyscallOutcome {
    pub rax: u64,
    pub rdx: Option<u64>,
    pub is_error: bool,
}

impl SyscallOutcome {
    pub const fn ok(val: u64) -> Self {
        Self {
            rax: val,
            rdx: None,
            is_error: false,
        }
    }

    pub const fn ok_pair(rax: u64, rdx: u64) -> Self {
        Self {
            rax,
            rdx: Some(rdx),
            is_error: false,
        }
    }

    pub const fn err(errno: u64) -> Self {
        Self {
            rax: errno,
            rdx: None,
            is_error: true,
        }
    }
}

/// Neutral datagram/stream socket flavour requested by the personality.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocketKind {
    Udp,
    Icmp,
    Tcp,
}

/// Neutral host operations provided by `kernel/` to the macOS personality.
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
    fn copy_from_user(&self, dst: &mut [u8], user_src: u64) -> Result<(), HostError>;
    fn copy_to_user(&self, user_dst: u64, src: &[u8]) -> Result<(), HostError>;
    fn open_file(&self, path: &str, flags: OpenFlags) -> Result<u32, HostError>;
    fn create_dir(&self, path: &str) -> Result<(), HostError>;
    fn remove_file(&self, path: &str) -> Result<(), HostError>;
    fn remove_dir(&self, path: &str) -> Result<(), HostError>;
    fn rename_path(&self, old_path: &str, new_path: &str) -> Result<(), HostError>;
    fn truncate_path(&self, path: &str, new_len: u64) -> Result<(), HostError>;
    fn truncate_handle(&self, handle: u32, new_len: u64) -> Result<(), HostError>;
    fn set_cwd(&self, path: &str) -> Result<(), HostError>;
    fn read_handle(&self, handle: u32, buf: &mut [u8]) -> Result<usize, HostError>;
    fn write_handle(&self, handle: u32, data: &[u8]) -> Result<usize, HostError>;
    fn pread_handle(&self, handle: u32, offset: u64, buf: &mut [u8]) -> Result<usize, HostError>;
    fn pwrite_handle(&self, handle: u32, offset: u64, data: &[u8]) -> Result<usize, HostError>;
    fn seek_handle(&self, handle: u32, whence: SeekWhence) -> Result<u64, HostError>;
    fn stat_handle(&self, handle: u32) -> Result<HandleStat, HostError>;
    fn dup_handle(&self, old: u32) -> Result<u32, HostError>;
    fn dup_handle_from(&self, old: u32, min_fd: u32, cloexec: bool) -> Result<u32, HostError>;
    fn dup_handle_to(&self, old: u32, new: u32) -> Result<(), HostError>;
    fn get_cloexec(&self, handle: u32) -> Result<bool, HostError>;
    fn set_cloexec(&self, handle: u32, cloexec: bool) -> Result<(), HostError>;
    fn get_handle_flags(&self, handle: u32) -> Result<HandleFlags, HostError>;
    fn set_handle_flags(&self, handle: u32, nonblock: bool, append: bool) -> Result<(), HostError>;
    fn create_pipe(&self) -> Result<(u32, u32), HostError>;
    fn poll_handle(&self, _handle: u32) -> Result<(bool, bool), HostError> {
        Err(HostError::NotSupported)
    }
    fn monotonic_ns(&self) -> u64 {
        0
    }
    fn sleep_ns(&self, _ns: u64) {}
    fn kqueue_create(&self) -> Result<u32, HostError> {
        Err(HostError::NotSupported)
    }
    fn kqueue_change(
        &self,
        _kq: u32,
        _ident: u64,
        _filter: i16,
        _flags: u16,
        _fflags: u32,
        _udata: u64,
    ) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn kqueue_collect(&self, _kq: u32, _out: &mut [(u64, i16, u64)]) -> Result<usize, HostError> {
        Err(HostError::NotSupported)
    }
    fn ulock_wait(
        &self,
        width_bytes: usize,
        addr: u64,
        expected: u64,
        timeout_ns: Option<u64>,
    ) -> Result<bool, HostError>;
    fn ulock_wake(&self, width_bytes: usize, addr: u64, wake_all: bool)
        -> Result<usize, HostError>;
    fn next_dir_entry(
        &self,
        handle: u32,
        name_buf: &mut [u8],
    ) -> Result<Option<(usize, bool)>, HostError>;
    fn close_handle(&self, handle: u32) -> Result<(), HostError>;
    fn fork_process(&self) -> Result<u64, HostError>;
    fn exec_path(&self, path: &str, argv: &[&str], envp: &[&str]) -> Result<(), HostError>;
    fn wait_process(&self, pid: u64) -> Result<(u64, i32), HostError>;
    fn wait_process_ex(&self, pid: u64) -> Result<(u64, i32, u8), HostError> {
        self.wait_process(pid).map(|(p, code)| (p, code, 0))
    }
    fn map_anonymous(
        &self,
        hint: Option<u64>,
        len: usize,
        perms: MapPerms,
        fixed: bool,
    ) -> Result<u64, HostError>;
    #[allow(clippy::too_many_arguments)]
    fn map_file(
        &self,
        hint: Option<u64>,
        len: usize,
        perms: MapPerms,
        fixed: bool,
        handle: u32,
        offset: u64,
        shared: bool,
    ) -> Result<u64, HostError>;
    fn sync_memory(&self, addr: u64, len: usize) -> Result<(), HostError>;
    fn protect_memory(&self, addr: u64, len: usize, perms: MapPerms) -> Result<(), HostError>;
    fn unmap_memory(&self, addr: u64, len: usize) -> Result<(), HostError>;
    fn current_pid(&self) -> u64;
    fn exit_process(&self, status: i32) -> !;
}

/// Returns `true` if `image` starts with `MH_MAGIC_64` (`0xFEEDFACF`).
pub fn matches_magic(image: &[u8]) -> bool {
    macho64::is_macho64_magic(image)
}

/// Parses and validates a Mach-O 64-bit `x86_64` executable (`MH_EXECUTE`) into neutral load segments.
pub fn parse_binary<'a>(image: &'a [u8]) -> Result<BinaryImage<'a>, HostError> {
    macho64::parse_macho64(image)
}

/// Parses and validates a Mach-O 64-bit dynamic library (`MH_DYLIB`) with an optional `load_bias`.
pub fn parse_dylib<'a>(image: &'a [u8], load_bias: u64) -> Result<BinaryImage<'a>, HostError> {
    macho64::parse_macho64_with_bias(image, load_bias, true)
}

/// Resolves an exported external symbol in a parsed `MH_DYLIB` image via `LC_SYMTAB`.
pub fn resolve_dylib_symbol(
    dylib_parsed: &BinaryImage<'_>,
    dylib_bytes: &[u8],
    symbol_name: &str,
) -> Result<u64, HostError> {
    macho64::resolve_dylib_symbol(dylib_parsed, dylib_bytes, symbol_name)
}

/// Binds all `S_NON_LAZY_SYMBOL_POINTERS` (`__DATA,__got`) slots in `exe_parsed` using
/// `LC_DYSYMTAB` + `LC_SYMTAB` and writes the resolved 64-bit symbol addresses via `write_u64`.
pub fn bind_dylib_imports<R, W>(
    exe_parsed: &BinaryImage<'_>,
    exe_bytes: &[u8],
    resolve_sym: R,
    write_u64: W,
) -> Result<usize, HostError>
where
    R: FnMut(&str) -> Result<u64, HostError>,
    W: FnMut(u64, u64) -> Result<(), HostError>,
{
    macho64::bind_non_lazy_pointers(exe_parsed, exe_bytes, resolve_sym, write_u64)
}

/// Builds the initial Darwin `x86_64` user stack (`argc`, `argv[..]`, `NULL`, `envp[..]`, `NULL`, `apple[0]`, `NULL`),
/// returning the 16-byte-aligned initial `RSP`.
pub fn build_initial_stack(
    stack_page: &mut [u8],
    stack_top_vaddr: u64,
    argv: &[&[u8]],
    envp: &[&[u8]],
) -> Result<u64, HostError> {
    const MAX_ITEMS: usize = 16;

    let page_len = stack_page.len();
    if page_len < 512 || (stack_top_vaddr & 0xF) != 0 {
        return Err(HostError::InvalidArgument);
    }

    let argc = argv.len().min(MAX_ITEMS);
    let envc = envp.len().min(MAX_ITEMS);

    let mut cursor = page_len;
    let mut argv_ptrs = [0u64; MAX_ITEMS];
    let mut envp_ptrs = [0u64; MAX_ITEMS];

    for i in (0..envc).rev() {
        let s = envp[i];
        let need = s.len().checked_add(1).ok_or(HostError::InvalidArgument)?;
        if need > cursor {
            return Err(HostError::OutOfMemory);
        }
        cursor -= need;
        stack_page[cursor..cursor + s.len()].copy_from_slice(s);
        stack_page[cursor + s.len()] = 0;
        envp_ptrs[i] = stack_top_vaddr - (page_len - cursor) as u64;
    }

    for i in (0..argc).rev() {
        let s = argv[i];
        let need = s.len().checked_add(1).ok_or(HostError::InvalidArgument)?;
        if need > cursor {
            return Err(HostError::OutOfMemory);
        }
        cursor -= need;
        stack_page[cursor..cursor + s.len()].copy_from_slice(s);
        stack_page[cursor + s.len()] = 0;
        argv_ptrs[i] = stack_top_vaddr - (page_len - cursor) as u64;
    }

    cursor &= !0xF;

    // Frame qwords: 1 (argc) + argc + 1 (NULL) + envc + 1 (NULL) + 2 (apple[0] + NULL)
    let total_words = 1 + argc + 1 + envc + 1 + 2;
    let aligned_words = (total_words + 1) & !1;
    let frame_bytes = aligned_words * 8;
    if frame_bytes > cursor {
        return Err(HostError::OutOfMemory);
    }
    let rsp_off = cursor - frame_bytes;
    let initial_rsp = stack_top_vaddr - (page_len - rsp_off) as u64;

    let mut w_idx = 0usize;
    let mut push_word = |val: u64| {
        let off = rsp_off + w_idx * 8;
        stack_page[off..off + 8].copy_from_slice(&val.to_le_bytes());
        w_idx += 1;
    };

    push_word(argc as u64);
    for i in 0..argc {
        push_word(argv_ptrs[i]);
    }
    push_word(0);
    for i in 0..envc {
        push_word(envp_ptrs[i]);
    }
    push_word(0);
    push_word(if argc > 0 { argv_ptrs[0] } else { 0 });
    push_word(0);

    Ok(initial_rsp)
}

#[cfg(test)]
mod stack_tests {
    use super::*;

    #[test]
    fn builds_aligned_darwin_stack_with_argv_and_envp() {
        let mut page = [0u8; 4096];
        let top = 0x0000_7FFF_F000_4000u64;
        let rsp = build_initial_stack(
            &mut page,
            top,
            &[b"/bin/mac_app.macho", b"--flag"],
            &[b"HOME=/home/roket"],
        )
        .unwrap();
        assert_eq!(rsp & 0xF, 0);
        let off = (rsp - (top - 4096)) as usize;
        let argc = u64::from_le_bytes(page[off..off + 8].try_into().unwrap());
        assert_eq!(argc, 2);
        let env0_ptr = u64::from_le_bytes(page[off + 32..off + 40].try_into().unwrap());
        assert!(env0_ptr > top - 4096 && env0_ptr < top);
    }
}
