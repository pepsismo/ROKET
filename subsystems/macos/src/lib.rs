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
    WouldBlock,
    OutOfMemory,
    NotSupported,
    IoError,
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
    fn copy_from_user(&self, dst: &mut [u8], user_src: u64) -> Result<(), HostError>;
    fn copy_to_user(&self, user_dst: u64, src: &[u8]) -> Result<(), HostError>;
    fn open_file(&self, path: &str, flags: OpenFlags) -> Result<u32, HostError>;
    fn read_handle(&self, handle: u32, buf: &mut [u8]) -> Result<usize, HostError>;
    fn write_handle(&self, handle: u32, data: &[u8]) -> Result<usize, HostError>;
    fn seek_handle(&self, handle: u32, whence: SeekWhence) -> Result<u64, HostError>;
    fn stat_handle(&self, handle: u32) -> Result<HandleStat, HostError>;
    fn close_handle(&self, handle: u32) -> Result<(), HostError>;
    fn fork_process(&self) -> Result<u64, HostError>;
    fn exec_path(&self, path: &str, argv: &[&str]) -> Result<(), HostError>;
    fn wait_process(&self, pid: u64) -> Result<(u64, i32), HostError>;
    fn map_anonymous(
        &self,
        hint: Option<u64>,
        len: usize,
        perms: MapPerms,
        fixed: bool,
    ) -> Result<u64, HostError>;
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
