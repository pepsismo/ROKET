use core::mem::{offset_of, size_of};

use crate::{
    HandleKind, HostError, MapPerms, OpenFlags, SeekWhence, SocketKind, SyscallHost, SyscallOutcome,
};

const SYSCALL_CLASS_SHIFT: u64 = 24;
const SYSCALL_CLASS_UNIX: u64 = 2;

const BSD_EXIT: u64 = 1;
const BSD_FORK: u64 = 2;
const BSD_READ: u64 = 3;
const BSD_WRITE: u64 = 4;
const BSD_OPEN: u64 = 5;
const BSD_CLOSE: u64 = 6;
const BSD_WAIT4: u64 = 7;
const BSD_GETPID: u64 = 20;
const BSD_RECVFROM: u64 = 29;
const BSD_EXECVE: u64 = 59;
const BSD_MUNMAP: u64 = 73;
const BSD_MPROTECT: u64 = 74;
const BSD_MMAP: u64 = 197;
const BSD_LSEEK: u64 = 199;
const BSD_STAT64: u64 = 338;
const BSD_FSTAT64: u64 = 339;
const BSD_SOCKET: u64 = 97;
const BSD_CONNECT: u64 = 98;
const BSD_BIND: u64 = 104;
const BSD_SENDTO: u64 = 133;

// Darwin socket constants (bsd/sys/socket.h, bsd/netinet/in.h)
const AF_INET: u64 = 2;
const SOCK_STREAM: u64 = 1;
const SOCK_DGRAM: u64 = 2;
const IPPROTO_ICMP: u64 = 1;
const IPPROTO_TCP: u64 = 6;
const IPPROTO_UDP: u64 = 17;
const SOCKADDR_IN_LEN: usize = 16;
const MAX_DGRAM: usize = 1500;

// Darwin open(2) flags (bsd/sys/fcntl.h)
const O_ACCMODE: u64 = 0x0003;
const O_RDONLY: u64 = 0x0000;
const O_WRONLY: u64 = 0x0001;
const O_RDWR: u64 = 0x0002;
const O_CREAT: u64 = 0x0200;
const O_TRUNC: u64 = 0x0400;

// Darwin mmap(2) flags (bsd/sys/mman.h)
const PROT_READ: u64 = 1;
const PROT_WRITE: u64 = 2;
const PROT_EXEC: u64 = 4;
const MAP_FIXED: u64 = 0x0010;
const MAP_ANON: u64 = 0x1000;

// Darwin errno values (bsd/sys/errno.h)
const ENOENT: u64 = 2;
const EIO: u64 = 5;
const EBADF: u64 = 9;
const ENOMEM: u64 = 12;
const EACCES: u64 = 13;
const EFAULT: u64 = 14;
const EBUSY: u64 = 16;
const EEXIST: u64 = 17;
const EINVAL: u64 = 22;
const EAGAIN: u64 = 35;
const ENOSYS: u64 = 78;
const ECHILD: u64 = 10;
const ESPIPE: u64 = 29;

/// Darwin `struct stat64` (`xnu/bsd/sys/stat.h`, 144 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
struct DarwinStat64 {
    st_dev: i32,
    st_mode: u16,
    st_nlink: u16,
    st_ino: u64,
    st_uid: u32,
    st_gid: u32,
    st_rdev: i32,
    _pad0: u32,
    st_times: [u8; 64],
    st_size: i64,
    st_blocks: i64,
    st_blksize: i32,
    st_flags: u32,
    st_gen: u32,
    st_lspare: i32,
    st_qspare: [i64; 2],
}

const _: () = assert!(size_of::<DarwinStat64>() == 144);
const _: () = assert!(offset_of!(DarwinStat64, st_mode) == 4);
const _: () = assert!(offset_of!(DarwinStat64, st_size) == 96);

const MAX_IO_CHUNK: usize = 4096;
const MAX_PATH_LEN: usize = 256;

fn to_darwin_errno(err: HostError) -> u64 {
    match err {
        HostError::BadHandle => EBADF,
        HostError::BadAddress => EFAULT,
        HostError::InvalidArgument => EINVAL,
        HostError::PermissionDenied => EACCES,
        HostError::NotFound => ENOENT,
        HostError::AlreadyExists => EEXIST,
        HostError::WouldBlock => EAGAIN,
        HostError::OutOfMemory => ENOMEM,
        HostError::NotSupported => ENOSYS,
        HostError::IoError => EIO,
        HostError::Busy => EBUSY,
    }
}

fn parse_fd(raw: u64) -> Option<u32> {
    let signed = raw as i32;
    if signed < 0 {
        None
    } else {
        Some(signed as u32)
    }
}

fn copy_user_cstr(ops: &dyn SyscallHost, ptr: u64, out: &mut [u8]) -> Result<usize, u64> {
    if ptr == 0 || out.is_empty() {
        return Err(EFAULT);
    }
    let mut len = 0usize;
    while len < out.len() {
        let mut byte = [0u8; 1];
        let addr = ptr.checked_add(len as u64).ok_or(EFAULT)?;
        ops.copy_from_user(&mut byte, addr)
            .map_err(to_darwin_errno)?;
        if byte[0] == 0 {
            return Ok(len);
        }
        out[len] = byte[0];
        len += 1;
    }
    Err(EINVAL)
}

fn sys_read(ops: &dyn SyscallHost, fd_raw: u64, buf_ptr: u64, count_raw: u64) -> SyscallOutcome {
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    let Ok(count) = usize::try_from(count_raw) else {
        return SyscallOutcome::err(EINVAL);
    };
    if count == 0 {
        return SyscallOutcome::ok(0);
    }
    let to_read = count.min(MAX_IO_CHUNK);
    let mut kbuf = [0u8; MAX_IO_CHUNK];
    match ops.read_handle(fd, &mut kbuf[..to_read]) {
        Ok(0) => SyscallOutcome::ok(0),
        Ok(n) => match ops.copy_to_user(buf_ptr, &kbuf[..n]) {
            Ok(()) => SyscallOutcome::ok(n as u64),
            Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
        },
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_write(ops: &dyn SyscallHost, fd_raw: u64, buf_ptr: u64, count_raw: u64) -> SyscallOutcome {
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    let Ok(count) = usize::try_from(count_raw) else {
        return SyscallOutcome::err(EINVAL);
    };
    if count == 0 {
        return SyscallOutcome::ok(0);
    }
    let mut written = 0usize;
    let mut kbuf = [0u8; MAX_IO_CHUNK];
    while written < count {
        let chunk = (count - written).min(MAX_IO_CHUNK);
        let Some(src) = buf_ptr.checked_add(written as u64) else {
            return SyscallOutcome::err(EFAULT);
        };
        if let Err(e) = ops.copy_from_user(&mut kbuf[..chunk], src) {
            return if written > 0 {
                SyscallOutcome::ok(written as u64)
            } else {
                SyscallOutcome::err(to_darwin_errno(e))
            };
        }
        match ops.write_handle(fd, &kbuf[..chunk]) {
            Ok(0) => break,
            Ok(n) => written += n,
            Err(e) => {
                return if written > 0 {
                    SyscallOutcome::ok(written as u64)
                } else {
                    SyscallOutcome::err(to_darwin_errno(e))
                };
            }
        }
    }
    SyscallOutcome::ok(written as u64)
}

fn sys_open(ops: &dyn SyscallHost, path_ptr: u64, flags: u64) -> SyscallOutcome {
    let acc = flags & O_ACCMODE;
    let (read, write) = match acc {
        O_RDONLY => (true, false),
        O_WRONLY => (false, true),
        O_RDWR => (true, true),
        _ => return SyscallOutcome::err(EINVAL),
    };
    let mut buf = [0u8; MAX_PATH_LEN];
    let len = match copy_user_cstr(ops, path_ptr, &mut buf) {
        Ok(n) if n > 0 => n,
        Ok(_) => return SyscallOutcome::err(EINVAL),
        Err(e) => return SyscallOutcome::err(e),
    };
    let Ok(path) = core::str::from_utf8(&buf[..len]) else {
        return SyscallOutcome::err(EINVAL);
    };
    let open_flags = OpenFlags {
        read,
        write,
        create: (flags & O_CREAT) != 0,
        truncate: (flags & O_TRUNC) != 0,
    };
    match ops.open_file(path, open_flags) {
        Ok(fd) => SyscallOutcome::ok(u64::from(fd)),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_close(ops: &dyn SyscallHost, fd_raw: u64) -> SyscallOutcome {
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    match ops.close_handle(fd) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_mmap(
    ops: &dyn SyscallHost,
    addr: u64,
    len_raw: u64,
    prot: u64,
    flags: u64,
) -> SyscallOutcome {
    if (flags & MAP_ANON) == 0 {
        return SyscallOutcome::err(ENOSYS);
    }
    let Ok(len) = usize::try_from(len_raw) else {
        return SyscallOutcome::err(EINVAL);
    };
    if len == 0 {
        return SyscallOutcome::err(EINVAL);
    }
    let perms = MapPerms {
        read: (prot & PROT_READ) != 0,
        write: (prot & PROT_WRITE) != 0,
        exec: (prot & PROT_EXEC) != 0,
    };
    if perms.write && perms.exec {
        return SyscallOutcome::err(EACCES);
    }
    let hint = if addr == 0 { None } else { Some(addr) };
    let fixed = (flags & MAP_FIXED) != 0;
    match ops.map_anonymous(hint, len, perms, fixed) {
        Ok(mapped) => SyscallOutcome::ok(mapped),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_munmap(ops: &dyn SyscallHost, addr: u64, len_raw: u64) -> SyscallOutcome {
    let Ok(len) = usize::try_from(len_raw) else {
        return SyscallOutcome::err(EINVAL);
    };
    if len == 0 {
        return SyscallOutcome::err(EINVAL);
    }
    match ops.unmap_memory(addr, len) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_mprotect(ops: &dyn SyscallHost, addr: u64, len_raw: u64, prot: u64) -> SyscallOutcome {
    let Ok(len) = usize::try_from(len_raw) else {
        return SyscallOutcome::err(EINVAL);
    };
    if len == 0 {
        return SyscallOutcome::err(EINVAL);
    }
    let perms = MapPerms {
        read: (prot & PROT_READ) != 0,
        write: (prot & PROT_WRITE) != 0,
        exec: (prot & PROT_EXEC) != 0,
    };
    if perms.write && perms.exec {
        return SyscallOutcome::err(EACCES);
    }
    match ops.protect_memory(addr, len, perms) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn read_sockaddr_in(
    ops: &dyn SyscallHost,
    addr_ptr: u64,
    addr_len: u64,
) -> Result<([u8; 4], u16), u64> {
    if addr_ptr == 0 || (addr_len as usize) < SOCKADDR_IN_LEN {
        return Err(EINVAL);
    }
    let mut raw = [0u8; SOCKADDR_IN_LEN];
    ops.copy_from_user(&mut raw, addr_ptr)
        .map_err(to_darwin_errno)?;
    // raw[0] = sin_len, raw[1] = sin_family
    if u64::from(raw[1]) != AF_INET {
        return Err(EINVAL);
    }
    Ok(([raw[4], raw[5], raw[6], raw[7]], u16::from_be_bytes([raw[2], raw[3]])))
}

fn sys_socket(ops: &dyn SyscallHost, domain: u64, ty: u64, proto: u64) -> SyscallOutcome {
    if domain != AF_INET {
        return SyscallOutcome::err(EINVAL);
    }
    let kind = match (ty, proto) {
        (SOCK_STREAM, 0 | IPPROTO_TCP) => SocketKind::Tcp,
        (SOCK_DGRAM, 0 | IPPROTO_UDP) => SocketKind::Udp,
        (SOCK_DGRAM, IPPROTO_ICMP) => SocketKind::Icmp,
        _ => return SyscallOutcome::err(EINVAL),
    };
    match ops.socket_create(kind) {
        Ok(fd) => SyscallOutcome::ok(u64::from(fd)),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_connect(ops: &dyn SyscallHost, fd_raw: u64, addr_ptr: u64, addr_len: u64) -> SyscallOutcome {
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    let (ip, port) = match read_sockaddr_in(ops, addr_ptr, addr_len) {
        Ok(v) => v,
        Err(e) => return SyscallOutcome::err(e),
    };
    match ops.socket_connect(fd, ip, port) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_bind(ops: &dyn SyscallHost, fd_raw: u64, addr_ptr: u64, addr_len: u64) -> SyscallOutcome {
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    let (_ip, port) = match read_sockaddr_in(ops, addr_ptr, addr_len) {
        Ok(v) => v,
        Err(e) => return SyscallOutcome::err(e),
    };
    match ops.socket_bind(fd, port) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_sendto(
    ops: &dyn SyscallHost,
    fd_raw: u64,
    buf_ptr: u64,
    len_raw: u64,
    addr_ptr: u64,
    addr_len: u64,
) -> SyscallOutcome {
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    let len = len_raw as usize;
    if len > MAX_DGRAM {
        return SyscallOutcome::err(EINVAL);
    }
    let (ip, port) = match read_sockaddr_in(ops, addr_ptr, addr_len) {
        Ok(v) => v,
        Err(e) => return SyscallOutcome::err(e),
    };
    let mut kbuf = [0u8; MAX_DGRAM];
    if len > 0 {
        if let Err(e) = ops.copy_from_user(&mut kbuf[..len], buf_ptr) {
            return SyscallOutcome::err(to_darwin_errno(e));
        }
    }
    match ops.socket_send_to(fd, ip, port, &kbuf[..len]) {
        Ok(n) => SyscallOutcome::ok(n as u64),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_recvfrom(
    ops: &dyn SyscallHost,
    fd_raw: u64,
    buf_ptr: u64,
    len_raw: u64,
    addr_ptr: u64,
    addrlen_ptr: u64,
) -> SyscallOutcome {
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    let want = (len_raw as usize).min(MAX_DGRAM);
    let mut kbuf = [0u8; MAX_DGRAM];
    let (n, ip, port) = match ops.socket_recv_from(fd, &mut kbuf[..want]) {
        Ok(v) => v,
        Err(e) => return SyscallOutcome::err(to_darwin_errno(e)),
    };
    if let Err(e) = ops.copy_to_user(buf_ptr, &kbuf[..n]) {
        return SyscallOutcome::err(to_darwin_errno(e));
    }
    if addr_ptr != 0 {
        let mut sa = [0u8; SOCKADDR_IN_LEN];
        sa[0] = SOCKADDR_IN_LEN as u8; // sin_len
        sa[1] = AF_INET as u8; // sin_family
        sa[2..4].copy_from_slice(&port.to_be_bytes());
        sa[4..8].copy_from_slice(&ip);
        if let Err(e) = ops.copy_to_user(addr_ptr, &sa) {
            return SyscallOutcome::err(to_darwin_errno(e));
        }
        if addrlen_ptr != 0 {
            if let Err(e) =
                ops.copy_to_user(addrlen_ptr, &(SOCKADDR_IN_LEN as u32).to_le_bytes())
            {
                return SyscallOutcome::err(to_darwin_errno(e));
            }
        }
    }
    SyscallOutcome::ok(n as u64)
}

fn sys_lseek(ops: &dyn SyscallHost, fd_raw: u64, offset_raw: u64, whence: u64) -> SyscallOutcome {
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    let signed = offset_raw as i64;
    let sw = match whence {
        0 => {
            if signed < 0 {
                return SyscallOutcome::err(EINVAL);
            }
            SeekWhence::Start(signed as u64)
        }
        1 => SeekWhence::Current(signed),
        2 => SeekWhence::End(signed),
        _ => return SyscallOutcome::err(EINVAL),
    };
    match ops.seek_handle(fd, sw) {
        Ok(pos) => SyscallOutcome::ok(pos),
        Err(HostError::NotSupported) => SyscallOutcome::err(ESPIPE),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_fstat64(ops: &dyn SyscallHost, fd_raw: u64, stat_ptr: u64) -> SyscallOutcome {
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    let meta = match ops.stat_handle(fd) {
        Ok(m) => m,
        Err(e) => return SyscallOutcome::err(to_darwin_errno(e)),
    };
    let mode: u16 = match meta.kind {
        HandleKind::File => 0o100644,
        HandleKind::Directory => 0o040755,
        HandleKind::Console => 0o020666,
        HandleKind::Pipe => 0o010666,
        HandleKind::Socket => 0o140666,
        HandleKind::Other => 0o100644,
    };
    let st = DarwinStat64 {
        st_dev: 1,
        st_mode: mode,
        st_nlink: 1,
        st_ino: u64::from(fd) + 1,
        st_uid: 0,
        st_gid: 0,
        st_rdev: 0,
        _pad0: 0,
        st_times: [0u8; 64],
        st_size: meta.size as i64,
        st_blocks: ((meta.size + 511) / 512) as i64,
        st_blksize: 4096,
        st_flags: 0,
        st_gen: 0,
        st_lspare: 0,
        st_qspare: [0; 2],
    };
    // SAFETY: `DarwinStat64` is `#[repr(C)]` (144 bytes) with all fields initialized.
    let raw = unsafe {
        core::slice::from_raw_parts(
            (&st as *const DarwinStat64) as *const u8,
            size_of::<DarwinStat64>(),
        )
    };
    match ops.copy_to_user(stat_ptr, raw) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_stat64(ops: &dyn SyscallHost, path_ptr: u64, stat_ptr: u64) -> SyscallOutcome {
    let mut buf = [0u8; MAX_PATH_LEN];
    let len = match copy_user_cstr(ops, path_ptr, &mut buf) {
        Ok(n) if n > 0 => n,
        Ok(_) => return SyscallOutcome::err(EINVAL),
        Err(e) => return SyscallOutcome::err(e),
    };
    let Ok(path) = core::str::from_utf8(&buf[..len]) else {
        return SyscallOutcome::err(EINVAL);
    };
    let fd = match ops.open_file(
        path,
        OpenFlags {
            read: true,
            write: false,
            create: false,
            truncate: false,
        },
    ) {
        Ok(f) => f,
        Err(e) => return SyscallOutcome::err(to_darwin_errno(e)),
    };
    let out = sys_fstat64(ops, u64::from(fd), stat_ptr);
    let _ = ops.close_handle(fd);
    out
}

fn sys_fork(ops: &dyn SyscallHost) -> SyscallOutcome {
    match ops.fork_process() {
        // Parent receives `RAX = child_pid, RDX = 0, CF = 0`.
        // Child resumes from cloned TrapFrame with `RAX = 0, RDX = 1, CF = 0`.
        Ok(child_pid) => SyscallOutcome::ok_pair(child_pid, 0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_execve(ops: &dyn SyscallHost, path_ptr: u64, argv_ptr: u64) -> SyscallOutcome {
    let mut path_buf = [0u8; MAX_PATH_LEN];
    let plen = match copy_user_cstr(ops, path_ptr, &mut path_buf) {
        Ok(n) if n > 0 => n,
        Ok(_) => return SyscallOutcome::err(EINVAL),
        Err(e) => return SyscallOutcome::err(e),
    };
    let Ok(path) = core::str::from_utf8(&path_buf[..plen]) else {
        return SyscallOutcome::err(EINVAL);
    };

    const MAX_ARGS: usize = 8;
    let mut arg_storage = [[0u8; 128]; MAX_ARGS];
    let mut arg_lens = [0usize; MAX_ARGS];
    let mut argc = 0usize;

    if argv_ptr != 0 {
        while argc < MAX_ARGS {
            let mut ptr_raw = [0u8; 8];
            let Some(slot_addr) = argv_ptr.checked_add((argc * 8) as u64) else {
                return SyscallOutcome::err(EFAULT);
            };
            if let Err(e) = ops.copy_from_user(&mut ptr_raw, slot_addr) {
                return SyscallOutcome::err(to_darwin_errno(e));
            }
            let arg_uptr = u64::from_le_bytes(ptr_raw);
            if arg_uptr == 0 {
                break;
            }
            let alen = match copy_user_cstr(ops, arg_uptr, &mut arg_storage[argc]) {
                Ok(n) => n,
                Err(e) => return SyscallOutcome::err(e),
            };
            arg_lens[argc] = alen;
            argc += 1;
        }
    }

    let mut argv_strs: [&str; MAX_ARGS] = [""; MAX_ARGS];
    if argc == 0 {
        argv_strs[0] = path;
        argc = 1;
    } else {
        for i in 0..argc {
            let Ok(s) = core::str::from_utf8(&arg_storage[i][..arg_lens[i]]) else {
                return SyscallOutcome::err(EINVAL);
            };
            argv_strs[i] = s;
        }
    }

    match ops.exec_path(path, &argv_strs[..argc]) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_wait4(ops: &dyn SyscallHost, pid_raw: u64, status_ptr: u64) -> SyscallOutcome {
    let pid_i32 = pid_raw as i32;
    if pid_i32 <= 0 {
        return SyscallOutcome::err(ECHILD);
    }
    match ops.wait_process(pid_i32 as u64) {
        Ok((reaped_pid, exit_code)) => {
            if status_ptr != 0 {
                let wstatus: i32 = (exit_code & 0xFF) << 8;
                if let Err(e) = ops.copy_to_user(status_ptr, &wstatus.to_le_bytes()) {
                    return SyscallOutcome::err(to_darwin_errno(e));
                }
            }
            SyscallOutcome::ok(reaped_pid)
        }
        Err(_) => SyscallOutcome::err(ECHILD),
    }
}

/// Dispatches a Darwin `x86_64` syscall (`RAX = (class << 24) | number`).
pub fn dispatch(ops: &dyn SyscallHost, raw_nr: u64, args: [u64; 6]) -> SyscallOutcome {
    let class = (raw_nr >> SYSCALL_CLASS_SHIFT) & 0xFF;
    let nr = raw_nr & 0x00FF_FFFF;

    if class != SYSCALL_CLASS_UNIX {
        return SyscallOutcome::err(ENOSYS);
    }

    match nr {
        BSD_EXIT => {
            let status = (args[0] as i32) & 0xFF;
            ops.exit_process(status);
        }
        BSD_FORK => sys_fork(ops),
        BSD_READ => sys_read(ops, args[0], args[1], args[2]),
        BSD_WRITE => sys_write(ops, args[0], args[1], args[2]),
        BSD_OPEN => sys_open(ops, args[0], args[1]),
        BSD_CLOSE => sys_close(ops, args[0]),
        BSD_WAIT4 => sys_wait4(ops, args[0], args[1]),
        BSD_GETPID => SyscallOutcome::ok(ops.current_pid()),
        BSD_EXECVE => sys_execve(ops, args[0], args[1]),
        BSD_MUNMAP => sys_munmap(ops, args[0], args[1]),
        BSD_MPROTECT => sys_mprotect(ops, args[0], args[1], args[2]),
        BSD_MMAP => sys_mmap(ops, args[0], args[1], args[2], args[3]),
        BSD_LSEEK => sys_lseek(ops, args[0], args[1], args[2]),
        BSD_STAT64 => sys_stat64(ops, args[0], args[1]),
        BSD_FSTAT64 => sys_fstat64(ops, args[0], args[1]),
        BSD_SOCKET => sys_socket(ops, args[0], args[1], args[2]),
        BSD_CONNECT => sys_connect(ops, args[0], args[1], args[2]),
        BSD_BIND => sys_bind(ops, args[0], args[1], args[2]),
        BSD_SENDTO => sys_sendto(ops, args[0], args[1], args[2], args[4], args[5]),
        BSD_RECVFROM => sys_recvfrom(ops, args[0], args[1], args[2], args[4], args[5]),
        _ => SyscallOutcome::err(ENOSYS),
    }
}
