#![no_std]

mod elf64;
mod errno;
mod syscall;

pub const PERSONALITY_ID: u8 = 2;

const AT_NULL: u64 = 0;
const AT_PHDR: u64 = 3;
const AT_PHENT: u64 = 4;
const AT_PHNUM: u64 = 5;
const AT_PAGESZ: u64 = 6;
const AT_BASE: u64 = 7;
const AT_ENTRY: u64 = 9;
const AT_UID: u64 = 11;
const AT_EUID: u64 = 12;
const AT_GID: u64 = 13;
const AT_EGID: u64 = 14;
const AT_CLKTCK: u64 = 17;
const AT_SECURE: u64 = 23;
const AT_RANDOM: u64 = 25;
const PAGE_SIZE: u64 = 4096;

/// Neutral error codes exchanged at the boundary between `kernel/` and `subsystems/linux/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostError {
    NotFound,
    AlreadyExists,
    Busy,
    CrossDevice,
    IsDirectory,
    NotDirectory,
    NoChild,
    BadHandle,
    WouldBlock,
    OutOfMemory,
    PermissionDenied,
    BadAddress,
    InvalidArgument,
    BrokenPipe,
    NotConnected,
    TimedOut,
    NotSupported,
}

/// Neutral segment descriptor returned by the binary loader to `kernel/`.
#[derive(Debug, Clone, Copy)]
pub struct BinarySegment<'a> {
    pub vaddr: u64,
    pub memsz: u64,
    pub data: &'a [u8],
    pub readable: bool,
    pub writable: bool,
    pub executable: bool,
}

/// Neutral framebuffer metadata exchanged between `kernel/` and `subsystems/linux/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrmFbInfo {
    pub fb_id: u32,
    pub handle: u32,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
    pub bpp: u32,
    pub depth: u32,
    pub pixel_format: u32,
}

/// Neutral loaded-image metadata returned to `kernel/`.
#[derive(Debug)]
pub struct BinaryImage<'a> {
    pub entry_ip: u64,
    pub load_bias: u64,
    pub phdr_vaddr: u64,
    pub phentsize: u16,
    pub phnum: u16,
    pub interp_path: Option<&'a str>,
    pub rela_vaddr: u64,
    pub rela_size: u64,
    pub max_vaddr: u64,
    pub segment_count: usize,
    segments: [Option<BinarySegment<'a>>; elf64::MAX_LOAD_SEGMENTS],
}

impl<'a> BinaryImage<'a> {
    pub fn segments(&self) -> impl Iterator<Item = &BinarySegment<'a>> {
        self.segments[..self.segment_count]
            .iter()
            .filter_map(|opt| opt.as_ref())
    }
}

/// Neutral memory protection request passed from `subsystems/linux/` to `kernel/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapPerms {
    pub read: bool,
    pub write: bool,
    pub exec: bool,
}

/// Neutral handle metadata returned by `kernel/`.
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

/// Neutral file open flags passed from `subsystems/linux/` to `kernel/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenFlags {
    pub read: bool,
    pub write: bool,
    pub create: bool,
    pub truncate: bool,
    pub directory: bool,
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

/// Neutral datagram socket flavour requested by the personality.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocketKind {
    Udp,
    Icmp,
    Tcp,
    UnixStream,
}

/// Neutral host operations provided by `kernel/` to the personality dispatcher.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct SignalContext {
    pub r8: u64,
    pub r9: u64,
    pub r10: u64,
    pub r11: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rbp: u64,
    pub rbx: u64,
    pub rdx: u64,
    pub rax: u64,
    pub rcx: u64,
    pub rsp: u64,
    pub rip: u64,
    pub rflags: u64,
    pub err: u64,
    pub trapno: u64,
    pub cr2: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalDisposition {
    DeliveredToUser,
    Ignored,
    TerminateDefault(u8),
}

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
    fn socket_local_addr(&self, handle: u32) -> Result<([u8; 4], u16), HostError>;
    fn socket_peer_addr(&self, handle: u32) -> Result<([u8; 4], u16), HostError>;
    fn socket_shutdown(&self, handle: u32, how: u8) -> Result<(), HostError>;
    fn socket_listen(&self, _handle: u32, _backlog: usize) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn socket_accept(
        &self,
        _handle: u32,
        _cloexec: bool,
        _nonblock: bool,
    ) -> Result<(u32, [u8; 4], u16), HostError> {
        Err(HostError::NotSupported)
    }
    fn unix_bind(&self, _handle: u32, _path: &str) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn unix_connect(&self, _handle: u32, _path: &str) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn unix_socketpair(&self, _cloexec: bool, _nonblock: bool) -> Result<(u32, u32), HostError> {
        Err(HostError::NotSupported)
    }
    fn unix_sendmsg(&self, _handle: u32, _data: &[u8], _fds: &[u32]) -> Result<usize, HostError> {
        Err(HostError::NotSupported)
    }
    fn unix_recvmsg(
        &self,
        _handle: u32,
        _buf: &mut [u8],
        _fds_out: &mut [u32],
        _nonblock: bool,
    ) -> Result<(usize, usize), HostError> {
        Err(HostError::NotSupported)
    }
    fn memfd_create(&self, _name: &str, _cloexec: bool) -> Result<u32, HostError> {
        Err(HostError::NotSupported)
    }
    fn copy_from_user(&self, dst: &mut [u8], user_src: u64) -> Result<(), HostError>;
    fn copy_to_user(&self, user_dst: u64, src: &[u8]) -> Result<(), HostError>;
    fn open_file(&self, path: &str, flags: OpenFlags) -> Result<u32, HostError>;
    fn create_dir(&self, path: &str) -> Result<(), HostError>;
    fn remove_path(&self, path: &str) -> Result<(), HostError>;
    fn remove_file(&self, path: &str) -> Result<(), HostError>;
    fn remove_dir(&self, path: &str) -> Result<(), HostError>;
    fn rename_path(&self, old_path: &str, new_path: &str, replace: bool) -> Result<(), HostError>;
    fn truncate_path(&self, path: &str, new_len: u64) -> Result<(), HostError>;
    fn truncate_handle(&self, handle: u32, new_len: u64) -> Result<(), HostError>;
    fn get_cwd(&self, buf: &mut [u8]) -> Result<usize, HostError>;
    fn set_cwd(&self, path: &str) -> Result<(), HostError>;
    fn read_link(&self, path: &str, buf: &mut [u8]) -> Result<usize, HostError>;
    fn read_handle(&self, handle: u32, buf: &mut [u8]) -> Result<usize, HostError>;
    fn write_handle(&self, handle: u32, data: &[u8]) -> Result<usize, HostError>;
    fn pread_handle(&self, handle: u32, offset: u64, buf: &mut [u8]) -> Result<usize, HostError>;
    fn pwrite_handle(&self, handle: u32, offset: u64, data: &[u8]) -> Result<usize, HostError>;
    fn seek_handle(&self, handle: u32, whence: SeekWhence) -> Result<u64, HostError>;
    fn stat_handle(&self, handle: u32) -> Result<HandleStat, HostError>;
    fn poll_handle(&self, handle: u32) -> Result<(bool, bool), HostError>;
    fn dup_handle(&self, old: u32) -> Result<u32, HostError>;
    fn dup_handle_from(&self, old: u32, min_fd: u32, cloexec: bool) -> Result<u32, HostError>;
    fn dup_handle_to(&self, old: u32, new: u32) -> Result<(), HostError>;
    fn dup_handle_to_with_flags(&self, old: u32, new: u32, cloexec: bool)
        -> Result<(), HostError>;
    fn get_cloexec(&self, handle: u32) -> Result<bool, HostError>;
    fn set_cloexec(&self, handle: u32, cloexec: bool) -> Result<(), HostError>;
    fn get_handle_flags(&self, handle: u32) -> Result<HandleFlags, HostError>;
    fn set_handle_flags(&self, handle: u32, nonblock: bool, append: bool) -> Result<(), HostError>;
    fn next_dir_entry(&self, handle: u32, name_buf: &mut [u8]) -> Result<Option<(usize, bool)>, HostError>;
    fn create_pipe(&self, cloexec: bool, nonblock: bool) -> Result<(u32, u32), HostError>;
    fn create_eventfd(
        &self,
        _initval: u32,
        _cloexec: bool,
        _nonblock: bool,
        _semaphore: bool,
    ) -> Result<u32, HostError> {
        Err(HostError::NotSupported)
    }
    fn epoll_create(&self, _cloexec: bool) -> Result<u32, HostError> {
        Err(HostError::NotSupported)
    }
    fn epoll_ctl(
        &self,
        _epfd: u32,
        _op: u32,
        _fd: u32,
        _events: u32,
        _user_data: u64,
    ) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn epoll_collect(&self, _epfd: u32, _out: &mut [(u32, u64)]) -> Result<usize, HostError> {
        Err(HostError::NotSupported)
    }
    fn futex_wait(
        &self,
        uaddr: u64,
        expected: u32,
        timeout_ns: Option<u64>,
    ) -> Result<bool, HostError>;
    fn futex_wake(&self, uaddr: u64, max_wake: usize) -> Result<usize, HostError>;
    fn futex_wait_bitset(
        &self,
        uaddr: u64,
        expected: u32,
        timeout_ns: Option<u64>,
        _bitset: u32,
    ) -> Result<bool, HostError> {
        self.futex_wait(uaddr, expected, timeout_ns)
    }
    fn futex_wake_bitset(
        &self,
        uaddr: u64,
        max_wake: usize,
        _bitset: u32,
    ) -> Result<usize, HostError> {
        self.futex_wake(uaddr, max_wake)
    }
    fn futex_requeue(
        &self,
        _uaddr: u64,
        _uaddr2: u64,
        _max_wake: usize,
        _max_requeue: usize,
        _cmp_val: Option<u32>,
    ) -> Result<usize, HostError> {
        Err(HostError::NotSupported)
    }
    fn create_timer(&self, _cloexec: bool, _nonblock: bool) -> Result<u32, HostError> {
        Err(HostError::NotSupported)
    }
    fn timer_set(
        &self,
        _handle: u32,
        _abstime: bool,
        _value_ns: u64,
        _interval_ns: u64,
    ) -> Result<(u64, u64), HostError> {
        Err(HostError::NotSupported)
    }
    fn timer_get(&self, _handle: u32) -> Result<(u64, u64), HostError> {
        Err(HostError::NotSupported)
    }
    fn create_fswatch(&self, _cloexec: bool, _nonblock: bool) -> Result<u32, HostError> {
        Err(HostError::NotSupported)
    }
    fn fswatch_add(&self, _handle: u32, _path: &str, _mask: u32) -> Result<i32, HostError> {
        Err(HostError::NotSupported)
    }
    fn fswatch_rm(&self, _handle: u32, _wd: i32) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn fswatch_pop(&self, _handle: u32, _name_out: &mut [u8]) -> Result<Option<(i32, u32, usize)>, HostError> {
        Err(HostError::NotSupported)
    }
    fn drm_is_card(&self, _handle: u32) -> bool {
        false
    }
    fn drm_set_master(&self, _handle: u32) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn drm_drop_master(&self, _handle: u32) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn drm_queue_event(&self, _handle: u32, _event: &[u8; 32]) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn drm_create_dumb(&self, _width: u32, _height: u32, _bpp: u32) -> Result<(u32, u32, u64), HostError> {
        Err(HostError::NotSupported)
    }
    fn drm_map_dumb(&self, _handle: u32) -> Result<u64, HostError> {
        Err(HostError::NotSupported)
    }
    fn drm_destroy_dumb(&self, _handle: u32) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn drm_add_fb(
        &self,
        _handle: u32,
        _width: u32,
        _height: u32,
        _pitch: u32,
        _bpp: u32,
        _depth: u32,
        _pixel_format: u32,
    ) -> Result<u32, HostError> {
        Err(HostError::NotSupported)
    }
    fn drm_list_fbs(&self, _out: &mut [u32]) -> usize {
        0
    }
    fn drm_get_fb(&self, _fb_id: u32) -> Result<DrmFbInfo, HostError> {
        Err(HostError::NotSupported)
    }
    fn drm_rm_fb(&self, _fb_id: u32) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn drm_dirty_fb(&self, _fb_id: u32, _clips: &[(u16, u16, u16, u16)]) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn drm_present_fb(&self, _fb_id: u32) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn drm_active_fb(&self) -> u32 {
        0
    }
    fn drm_vblank_status(&self, _advance: bool) -> (u32, u32, u32) {
        (0, 0, 0)
    }
    fn drm_crtc_state(&self) -> (u32, bool, u32) {
        (0, true, 0)
    }
    fn drm_set_crtc_state(&self, _active: Option<bool>, _mode_blob_id: Option<u32>) {}
    fn drm_create_blob(&self, _data: &[u8]) -> Result<u32, HostError> {
        Err(HostError::NotSupported)
    }
    fn drm_get_blob(&self, _blob_id: u32, _out: &mut [u8]) -> Result<usize, HostError> {
        Err(HostError::NotSupported)
    }
    fn drm_destroy_blob(&self, _blob_id: u32) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn input_device_info(&self, _handle: u32, _name_out: &mut [u8]) -> Option<(usize, bool)> {
        None
    }
    fn close_handle(&self, handle: u32) -> Result<(), HostError>;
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
    fn remap_memory(
        &self,
        old_addr: u64,
        old_len: usize,
        new_len: usize,
        may_move: bool,
        fixed_new_addr: Option<u64>,
    ) -> Result<u64, HostError>;
    fn protect_memory(&self, addr: u64, len: usize, perms: MapPerms) -> Result<(), HostError>;
    fn unmap_memory(&self, addr: u64, len: usize) -> Result<(), HostError>;
    fn brk(&self, new_brk: u64) -> u64;
    fn fork_process(&self) -> Result<u64, HostError>;
    fn fork_process_ex(
        &self,
        newsp: Option<u64>,
        tls: Option<u64>,
        clear_child_tid: u64,
        parent_set_tid: Option<u64>,
        child_set_tid: Option<u64>,
    ) -> Result<u64, HostError>;
    fn spawn_thread(
        &self,
        newsp: u64,
        tls: Option<u64>,
        clear_child_tid: u64,
        parent_set_tid: Option<u64>,
        child_set_tid: Option<u64>,
    ) -> Result<u64, HostError>;
    fn set_clear_child_tid(&self, uaddr: u64);
    fn has_thread_in_process(&self, pid: u64, tid: u64) -> bool;
    fn exec_path(&self, path: &str, argv: &[&str], envp: &[&str]) -> Result<(), HostError>;
    fn wait_process(&self, pid: u64) -> Result<(u64, i32), HostError>;
    fn wait_process_ex(&self, pid: u64) -> Result<(u64, i32, u8), HostError> {
        self.wait_process(pid).map(|(p, code)| (p, code, 0))
    }
    /// Non-blocking wait (`WNOHANG`). Returns `Ok(None)` when `pid` is still running.
    fn try_wait_process_ex(&self, pid: u64) -> Result<Option<(u64, i32, u8)>, HostError> {
        let _ = pid;
        Ok(None)
    }
    fn set_tls_base(&self, addr: u64) -> Result<(), HostError>;
    fn get_tls_base(&self) -> u64;
    fn monotonic_ns(&self) -> u64;
    fn sleep_ns(&self, ns: u64);
    fn get_sig_mask(&self) -> u64;
    fn set_sig_mask(&self, mask: u64);
    fn get_sig_action(&self, _sig: u8) -> (u64, u64, u64, u64) {
        (0, 0, 0, 0)
    }
    fn set_sig_action(&self, _sig: u8, _action: (u64, u64, u64, u64)) {}
    fn get_alt_stack(&self) -> (u64, i32, u64) {
        (0, 2, 0)
    }
    fn set_alt_stack(&self, _sp: u64, _flags: i32, _size: u64) {}
    fn take_pending_signal(&self, _blocked_mask: u64) -> Option<u8> {
        None
    }
    fn caller_signal_context(&self) -> Option<SignalContext> {
        None
    }
    fn sigreturn_restore(&self, _ctx: &SignalContext) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn kill_process(&self, pid: u64, sig: u32) -> Result<(), HostError>;
    fn fill_random(&self, dst: &mut [u8]);
    fn current_pid(&self) -> u64;
    fn current_tid(&self) -> u64;
    fn display_info(&self) -> Option<(u32, u32)>;
    fn flush_display(&self) -> Result<(), HostError> {
        Ok(())
    }
    /// Neutral console primitives: `(raw, echo)` line discipline and
    /// window size `(cols, rows)`. Real `termios`/`winsize` translation
    /// lives in `syscall.rs`; `None`/`Err` means "not a console".
    fn console_get_mode(&self, handle: u32) -> Result<(bool, bool), HostError>;
    fn console_set_mode(&self, handle: u32, raw: bool, echo: bool) -> Result<(), HostError>;
    fn console_size(&self, handle: u32) -> Result<(u16, u16), HostError>;
    fn set_console_size(
        &self,
        _handle: u32,
        _cols: u16,
        _rows: u16,
    ) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn pty_number(&self, _handle: u32) -> Result<u32, HostError> {
        Err(HostError::NotSupported)
    }
    fn pty_set_locked(&self, _handle: u32, _locked: bool) -> Result<(), HostError> {
        Err(HostError::NotSupported)
    }
    fn exit_thread(&self, status: i32) -> !;
    fn exit_process(&self, status: i32) -> !;
}

/// Returns `true` if `image` starts with the binary magic handled by this personality.
pub fn matches_magic(image: &[u8]) -> bool {
    elf64::is_elf_magic(image)
}

/// Auxiliary vector metadata passed to `build_initial_stack_with_aux`.
#[derive(Debug, Clone, Copy)]
pub struct AuxvInfo {
    pub phdr_vaddr: u64,
    pub phentsize: u64,
    pub phnum: u64,
    pub interp_base: u64,
    pub entry_ip: u64,
}

/// Parses and validates a binary image into neutral load segments.
pub fn parse_binary<'a>(image: &'a [u8]) -> Result<BinaryImage<'a>, HostError> {
    elf64::parse_elf64(image, None)
}

/// Parses an `ET_DYN` interpreter or shared object at an explicit `load_bias`.
pub fn parse_binary_at<'a>(image: &'a [u8], load_bias: u64) -> Result<BinaryImage<'a>, HostError> {
    elf64::parse_elf64(image, Some(load_bias))
}

/// Applies `R_X86_64_RELATIVE` relocations for `ET_DYN` (PIE) binaries.
pub fn apply_pie_relocations(
    parsed: &BinaryImage<'_>,
    read_bytes: impl FnMut(u64, &mut [u8]) -> Result<(), HostError>,
    write_u64: impl FnMut(u64, u64) -> Result<(), HostError>,
) -> Result<usize, HostError> {
    elf64::apply_pie_relocations(parsed, read_bytes, write_u64)
}

/// Builds the initial SysV AMD64 user stack (`argc`, `argv[..]`, `NULL`, `envp[..]`, `NULL`, `auxv`)
/// inside the top page `stack_page` (whose end virtual address is `stack_top_vaddr`),
/// returning the 16-byte-aligned initial `RSP`.
pub fn build_initial_stack(
    stack_page: &mut [u8],
    stack_top_vaddr: u64,
    entry_ip: u64,
    argv: &[&[u8]],
    envp: &[&[u8]],
) -> Result<u64, HostError> {
    build_initial_stack_with_aux(
        stack_page,
        stack_top_vaddr,
        AuxvInfo {
            phdr_vaddr: 0,
            phentsize: 56,
            phnum: 0,
            interp_base: 0,
            entry_ip,
        },
        argv,
        envp,
    )
}

pub fn build_initial_stack_with_aux(
    stack_page: &mut [u8],
    stack_top_vaddr: u64,
    aux: AuxvInfo,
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

    // Write envp strings from top of stack downward.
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

    // Write argv strings from cursor downward.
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

    // Place 16-byte AT_RANDOM seed right below the string area.
    if cursor < 16 {
        return Err(HostError::OutOfMemory);
    }
    cursor -= 16;
    let rand_seed: [u8; 16] = [
        0x52, 0x4f, 0x4b, 0x45, 0x54, 0x2d, 0x41, 0x55,
        0x58, 0x56, 0x2d, 0x53, 0x45, 0x45, 0x44, 0x01,
    ];
    stack_page[cursor..cursor + 16].copy_from_slice(&rand_seed);
    let at_random_ptr = stack_top_vaddr - (page_len - cursor) as u64;

    // Align downward to 16 bytes before laying out the pointer/auxv frame.
    cursor &= !0xF;

    // Total qwords: 1 (argc) + argc + 1 (NULL) + envc + 1 (NULL) + 28 (14 auxv pairs)
    let total_words = 1 + argc + 1 + envc + 1 + 28;
    // Pad by 1 qword if odd so final RSP is 16-byte aligned.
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
    push_word(AT_PHDR);
    push_word(aux.phdr_vaddr);
    push_word(AT_PHENT);
    push_word(aux.phentsize);
    push_word(AT_PHNUM);
    push_word(aux.phnum);
    push_word(AT_PAGESZ);
    push_word(PAGE_SIZE);
    push_word(AT_BASE);
    push_word(aux.interp_base);
    push_word(AT_ENTRY);
    push_word(aux.entry_ip);
    push_word(AT_UID);
    push_word(0);
    push_word(AT_EUID);
    push_word(0);
    push_word(AT_GID);
    push_word(0);
    push_word(AT_EGID);
    push_word(0);
    push_word(AT_CLKTCK);
    push_word(100);
    push_word(AT_SECURE);
    push_word(0);
    push_word(AT_RANDOM);
    push_word(at_random_ptr);
    push_word(AT_NULL);
    push_word(0);

    Ok(initial_rsp)
}

/// Dispatches a Ring 3 syscall into this personality using the neutral `SyscallHost`.
pub fn dispatch_syscall(ops: &dyn SyscallHost, nr: u64, args: [u64; 6]) -> i64 {
    syscall::dispatch(ops, nr, args)
}

pub use syscall::{deliver_signal_to_context, fault_vector_to_signal};

#[cfg(test)]
mod stack_tests {
    use super::*;

    #[test]
    fn builds_aligned_initial_stack_with_auxv() {
        let mut page = [0u8; 4096];
        let top = 0x0000_7FFF_F000_4000u64;
        let rsp = build_initial_stack(
            &mut page,
            top,
            0x401000,
            &[b"hello.elf", b"--flag"],
            &[b"PATH=/bin"],
        )
        .unwrap();
        assert_eq!(rsp & 0xF, 0);
        let off = (rsp - (top - 4096)) as usize;
        let argc = u64::from_le_bytes(page[off..off + 8].try_into().unwrap());
        assert_eq!(argc, 2);
        // Layout: argc(0), argv0(8), argv1(16), NULL(24), env0(32), NULL(40),
        // AT_PHDR(48..64), AT_PHENT(64..80), AT_PHNUM(80..96), AT_PAGESZ(96..112),
        // AT_BASE(112..128), AT_ENTRY(128..144), AT_NULL(144..160)
        let at_phdr = u64::from_le_bytes(page[off + 48..off + 56].try_into().unwrap());
        assert_eq!(at_phdr, AT_PHDR);
        let at_pagesz = u64::from_le_bytes(page[off + 96..off + 104].try_into().unwrap());
        let pagesz_val = u64::from_le_bytes(page[off + 104..off + 112].try_into().unwrap());
        assert_eq!(at_pagesz, AT_PAGESZ);
        assert_eq!(pagesz_val, 4096);
        let at_entry = u64::from_le_bytes(page[off + 128..off + 136].try_into().unwrap());
        let entry_val = u64::from_le_bytes(page[off + 136..off + 144].try_into().unwrap());
        assert_eq!(at_entry, AT_ENTRY);
        assert_eq!(entry_val, 0x401000);
        let at_rand = u64::from_le_bytes(page[off + 240..off + 248].try_into().unwrap());
        let rand_ptr = u64::from_le_bytes(page[off + 248..off + 256].try_into().unwrap());
        assert_eq!(at_rand, AT_RANDOM);
        assert!(rand_ptr >= top - 4096 && rand_ptr + 16 <= top);
    }
}
