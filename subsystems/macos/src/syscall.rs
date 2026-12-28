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
const BSD_UNLINK: u64 = 10;
const BSD_CHDIR: u64 = 12;
const BSD_GETPID: u64 = 20;
const BSD_RECVFROM: u64 = 29;
const BSD_ACCEPT: u64 = 30;
const BSD_ACCESS: u64 = 33;
const BSD_DUP: u64 = 41;
const BSD_PIPE: u64 = 42;
const BSD_EXECVE: u64 = 59;
const BSD_MSYNC: u64 = 65;
const BSD_MUNMAP: u64 = 73;
const BSD_MPROTECT: u64 = 74;
const BSD_DUP2: u64 = 90;
const BSD_FCNTL: u64 = 92;
const BSD_SELECT: u64 = 93;
const BSD_SOCKET: u64 = 97;
const BSD_CONNECT: u64 = 98;
const BSD_BIND: u64 = 104;
const BSD_LISTEN: u64 = 106;
const BSD_RENAME: u64 = 128;
const BSD_SENDTO: u64 = 133;
const BSD_MKDIR: u64 = 136;
const BSD_RMDIR: u64 = 137;
const BSD_PREAD: u64 = 153;
const BSD_PWRITE: u64 = 154;
const BSD_MMAP: u64 = 197;
const BSD_LSEEK: u64 = 199;
const BSD_TRUNCATE: u64 = 200;
const BSD_FTRUNCATE: u64 = 201;
const BSD_POLL: u64 = 230;
const BSD_STAT64: u64 = 338;
const BSD_FSTAT64: u64 = 339;
const BSD_GETDIRENTRIES64: u64 = 344;
const BSD_KQUEUE: u64 = 362;
const BSD_KEVENT: u64 = 363;
const BSD_FCNTL_NOCANCEL: u64 = 406;
const BSD_ULOCK_WAIT: u64 = 515;
const BSD_ULOCK_WAKE: u64 = 516;

// Darwin socket constants (bsd/sys/socket.h, bsd/netinet/in.h)
const AF_INET: u64 = 2;
const SOCK_STREAM: u64 = 1;
const SOCK_DGRAM: u64 = 2;
const IPPROTO_ICMP: u64 = 1;
const IPPROTO_TCP: u64 = 6;
const IPPROTO_UDP: u64 = 17;
const SOCKADDR_IN_LEN: usize = 16;
const MAX_DGRAM: usize = 1500;

// Darwin open(2) & fcntl(2) flags (bsd/sys/fcntl.h)
const O_ACCMODE: u64 = 0x0003;
const O_RDONLY: u64 = 0x0000;
const O_WRONLY: u64 = 0x0001;
const O_RDWR: u64 = 0x0002;
const O_NONBLOCK: u64 = 0x0004;
const O_APPEND: u64 = 0x0008;
const O_CREAT: u64 = 0x0200;
const O_TRUNC: u64 = 0x0400;
const O_CLOEXEC: u64 = 0x0100_0000;

const F_DUPFD: u64 = 0;
const F_GETFD: u64 = 1;
const F_SETFD: u64 = 2;
const F_GETFL: u64 = 3;
const F_SETFL: u64 = 4;
const F_DUPFD_CLOEXEC: u64 = 67;
const FD_CLOEXEC: u64 = 1;

// Darwin ulock constants (bsd/sys/ulock.h)
const UL_COMPARE_AND_WAIT: u32 = 1;
const UL_COMPARE_AND_WAIT_SHARED: u32 = 3;
const UL_COMPARE_AND_WAIT64: u32 = 5;
const UL_COMPARE_AND_WAIT64_SHARED: u32 = 6;
const ULF_WAKE_ALL: u32 = 0x0000_0100;

// Darwin mmap(2) & msync(2) flags (bsd/sys/mman.h)
const PROT_READ: u64 = 1;
const PROT_WRITE: u64 = 2;
const PROT_EXEC: u64 = 4;
const MAP_SHARED: u64 = 0x0001;
const MAP_PRIVATE: u64 = 0x0002;
const MAP_FIXED: u64 = 0x0010;
const MAP_ANON: u64 = 0x1000;
const MS_ASYNC: u64 = 0x0001;
const MS_INVALIDATE: u64 = 0x0002;
const MS_SYNC: u64 = 0x0010;

// Darwin errno values (bsd/sys/errno.h)
const ENOENT: u64 = 2;
const EIO: u64 = 5;
const EBADF: u64 = 9;
const ENOMEM: u64 = 12;
const EACCES: u64 = 13;
const EFAULT: u64 = 14;
const EEXIST: u64 = 17;
const EXDEV: u64 = 18;
const ENOTDIR: u64 = 20;
const EISDIR: u64 = 21;
const EINVAL: u64 = 22;
const EAGAIN: u64 = 35;
const EPIPE: u64 = 32;
const ETIMEDOUT: u64 = 60;
const ENOTEMPTY: u64 = 66;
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
        HostError::IsDirectory => EISDIR,
        HostError::NotDirectory => ENOTDIR,
        HostError::CrossDevice => EXDEV,
        HostError::WouldBlock => EAGAIN,
        HostError::OutOfMemory => ENOMEM,
        HostError::NotSupported => ENOSYS,
        HostError::IoError => EIO,
        HostError::BrokenPipe => EPIPE,
        HostError::TimedOut => ETIMEDOUT,
        HostError::Busy => ENOTEMPTY,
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
        cloexec: (flags & O_CLOEXEC) != 0,
        nonblock: (flags & O_NONBLOCK) != 0,
        append: (flags & O_APPEND) != 0,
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
    fd_raw: u64,
    offset: u64,
) -> SyscallOutcome {
    if len_raw == 0 {
        return SyscallOutcome::err(EINVAL);
    }
    let is_shared = (flags & MAP_SHARED) != 0;
    let is_private = (flags & MAP_PRIVATE) != 0;
    if is_shared == is_private {
        return SyscallOutcome::err(EINVAL);
    }
    let Some(aligned_u64) = len_raw.checked_add(0xFFF).map(|v| v & !0xFFF) else {
        return SyscallOutcome::err(EINVAL);
    };
    let Ok(aligned_len) = usize::try_from(aligned_u64) else {
        return SyscallOutcome::err(EINVAL);
    };
    let perms = MapPerms {
        read: (prot & PROT_READ) != 0,
        write: (prot & PROT_WRITE) != 0,
        exec: (prot & PROT_EXEC) != 0,
    };
    if perms.write && perms.exec {
        return SyscallOutcome::err(EACCES);
    }
    let fixed = (flags & MAP_FIXED) != 0;
    if fixed && (addr == 0 || (addr & 0xFFF) != 0) {
        return SyscallOutcome::err(EINVAL);
    }
    let hint = if addr == 0 { None } else { Some(addr) };
    if (flags & MAP_ANON) != 0 {
        return match ops.map_anonymous(hint, aligned_len, perms, fixed) {
            Ok(mapped) => SyscallOutcome::ok(mapped),
            Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
        };
    }
    if (offset & 0xFFF) != 0 || (offset as i64) < 0 {
        return SyscallOutcome::err(EINVAL);
    }
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    match ops.map_file(hint, aligned_len, perms, fixed, fd, offset, is_shared) {
        Ok(mapped) => SyscallOutcome::ok(mapped),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_msync(ops: &dyn SyscallHost, addr: u64, len_raw: u64, flags: u64) -> SyscallOutcome {
    if (addr & 0xFFF) != 0 {
        return SyscallOutcome::err(EINVAL);
    }
    if (flags & !(MS_ASYNC | MS_INVALIDATE | MS_SYNC)) != 0
        || (flags & (MS_ASYNC | MS_SYNC)) == (MS_ASYNC | MS_SYNC)
    {
        return SyscallOutcome::err(EINVAL);
    }
    if len_raw == 0 {
        return SyscallOutcome::ok(0);
    }
    let Some(aligned_u64) = len_raw.checked_add(0xFFF).map(|v| v & !0xFFF) else {
        return SyscallOutcome::err(EINVAL);
    };
    let Ok(aligned_len) = usize::try_from(aligned_u64) else {
        return SyscallOutcome::err(EINVAL);
    };
    match ops.sync_memory(addr, aligned_len) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_pread(
    ops: &dyn SyscallHost,
    fd_raw: u64,
    user_buf: u64,
    count_raw: u64,
    pos_raw: u64,
) -> SyscallOutcome {
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    if (pos_raw as i64) < 0 {
        return SyscallOutcome::err(EINVAL);
    }
    let Ok(count) = usize::try_from(count_raw) else {
        return SyscallOutcome::err(EINVAL);
    };
    if count == 0 {
        return match ops.pread_handle(fd, pos_raw, &mut []) {
            Ok(_) => SyscallOutcome::ok(0),
            Err(HostError::NotSupported) => SyscallOutcome::err(ESPIPE),
            Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
        };
    }
    let mut total = 0usize;
    let mut chunk = [0u8; 256];
    while total < count {
        let step = (count - total).min(chunk.len());
        let Some(cur_pos) = pos_raw.checked_add(total as u64) else {
            return SyscallOutcome::err(EINVAL);
        };
        match ops.pread_handle(fd, cur_pos, &mut chunk[..step]) {
            Ok(0) => break,
            Ok(n) => {
                let Some(dst) = user_buf.checked_add(total as u64) else {
                    return SyscallOutcome::err(EFAULT);
                };
                if let Err(e) = ops.copy_to_user(dst, &chunk[..n]) {
                    return if total > 0 {
                        SyscallOutcome::ok(total as u64)
                    } else {
                        SyscallOutcome::err(to_darwin_errno(e))
                    };
                }
                total += n;
                if n < step {
                    break;
                }
            }
            Err(HostError::NotSupported) => return SyscallOutcome::err(ESPIPE),
            Err(e) => {
                return if total > 0 {
                    SyscallOutcome::ok(total as u64)
                } else {
                    SyscallOutcome::err(to_darwin_errno(e))
                };
            }
        }
    }
    SyscallOutcome::ok(total as u64)
}

fn sys_pwrite(
    ops: &dyn SyscallHost,
    fd_raw: u64,
    user_buf: u64,
    count_raw: u64,
    pos_raw: u64,
) -> SyscallOutcome {
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    if (pos_raw as i64) < 0 {
        return SyscallOutcome::err(EINVAL);
    }
    let Ok(count) = usize::try_from(count_raw) else {
        return SyscallOutcome::err(EINVAL);
    };
    if count == 0 {
        return match ops.pwrite_handle(fd, pos_raw, &[]) {
            Ok(_) => SyscallOutcome::ok(0),
            Err(HostError::NotSupported) => SyscallOutcome::err(ESPIPE),
            Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
        };
    }
    let mut total = 0usize;
    let mut chunk = [0u8; 256];
    while total < count {
        let step = (count - total).min(chunk.len());
        let Some(src) = user_buf.checked_add(total as u64) else {
            return SyscallOutcome::err(EFAULT);
        };
        let Some(cur_pos) = pos_raw.checked_add(total as u64) else {
            return SyscallOutcome::err(EINVAL);
        };
        if let Err(e) = ops.copy_from_user(&mut chunk[..step], src) {
            return if total > 0 {
                SyscallOutcome::ok(total as u64)
            } else {
                SyscallOutcome::err(to_darwin_errno(e))
            };
        }
        match ops.pwrite_handle(fd, cur_pos, &chunk[..step]) {
            Ok(0) => break,
            Ok(n) => {
                total += n;
                if n < step {
                    break;
                }
            }
            Err(HostError::NotSupported) => return SyscallOutcome::err(ESPIPE),
            Err(e) => {
                return if total > 0 {
                    SyscallOutcome::ok(total as u64)
                } else {
                    SyscallOutcome::err(to_darwin_errno(e))
                };
            }
        }
    }
    SyscallOutcome::ok(total as u64)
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

fn sys_listen(ops: &dyn SyscallHost, fd_raw: u64, backlog_raw: u64) -> SyscallOutcome {
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    let backlog = (backlog_raw as i32).max(1) as usize;
    match ops.socket_listen(fd, backlog) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_accept(
    ops: &dyn SyscallHost,
    fd_raw: u64,
    addr_ptr: u64,
    addrlen_ptr: u64,
) -> SyscallOutcome {
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    if addr_ptr != 0 && addrlen_ptr == 0 {
        return SyscallOutcome::err(EFAULT);
    }
    let mut caller_len = 0usize;
    if addr_ptr != 0 {
        let mut raw_len = [0u8; 4];
        if let Err(e) = ops.copy_from_user(&mut raw_len, addrlen_ptr) {
            return SyscallOutcome::err(to_darwin_errno(e));
        }
        let len_i32 = i32::from_le_bytes(raw_len);
        if len_i32 < 0 {
            return SyscallOutcome::err(EINVAL);
        }
        caller_len = len_i32 as usize;
    }

    let (new_fd, rip, rport) = match ops.socket_accept(fd) {
        Ok(v) => v,
        Err(e) => return SyscallOutcome::err(to_darwin_errno(e)),
    };

    if addr_ptr != 0 {
        let mut sa = [0u8; SOCKADDR_IN_LEN];
        sa[0] = SOCKADDR_IN_LEN as u8;
        sa[1] = AF_INET as u8;
        sa[2..4].copy_from_slice(&rport.to_be_bytes());
        sa[4..8].copy_from_slice(&rip);
        let copy_len = caller_len.min(SOCKADDR_IN_LEN);
        if copy_len > 0
            && let Err(e) = ops.copy_to_user(addr_ptr, &sa[..copy_len])
        {
            let _ = ops.close_handle(new_fd);
            return SyscallOutcome::err(to_darwin_errno(e));
        }
        if let Err(e) = ops.copy_to_user(addrlen_ptr, &(SOCKADDR_IN_LEN as u32).to_le_bytes()) {
            let _ = ops.close_handle(new_fd);
            return SyscallOutcome::err(to_darwin_errno(e));
        }
    }
    SyscallOutcome::ok(u64::from(new_fd))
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
            cloexec: false,
            nonblock: false,
            append: false,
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

fn sys_execve(ops: &dyn SyscallHost, path_ptr: u64, argv_ptr: u64, envp_ptr: u64) -> SyscallOutcome {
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

    let mut env_storage = [[0u8; 128]; 12];
    let mut env_lens = [0usize; 12];
    let mut envc = 0usize;
    if envp_ptr != 0 {
        while envc < 12 {
            let mut ptr_raw = [0u8; 8];
            let Some(slot_addr) = envp_ptr.checked_add((envc * 8) as u64) else {
                return SyscallOutcome::err(EFAULT);
            };
            if let Err(e) = ops.copy_from_user(&mut ptr_raw, slot_addr) {
                return SyscallOutcome::err(to_darwin_errno(e));
            }
            let env_uptr = u64::from_le_bytes(ptr_raw);
            if env_uptr == 0 {
                break;
            }
            let elen = match copy_user_cstr(ops, env_uptr, &mut env_storage[envc]) {
                Ok(n) => n,
                Err(e) => return SyscallOutcome::err(e),
            };
            env_lens[envc] = elen;
            envc += 1;
        }
    }
    let mut env_strs: [&str; 12] = [""; 12];
    for i in 0..envc {
        let Ok(s) = core::str::from_utf8(&env_storage[i][..env_lens[i]]) else {
            return SyscallOutcome::err(EINVAL);
        };
        env_strs[i] = s;
    }

    match ops.exec_path(path, &argv_strs[..argc], &env_strs[..envc]) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn read_user_path<'a>(ops: &dyn SyscallHost, ptr: u64, buf: &'a mut [u8; MAX_PATH_LEN]) -> Result<&'a str, u64> {
    let n = copy_user_cstr(ops, ptr, buf)?;
    if n == 0 {
        return Err(EINVAL);
    }
    core::str::from_utf8(&buf[..n]).map_err(|_| EINVAL)
}

fn sys_chdir(ops: &dyn SyscallHost, path_ptr: u64) -> SyscallOutcome {
    let mut buf = [0u8; MAX_PATH_LEN];
    let path = match read_user_path(ops, path_ptr, &mut buf) {
        Ok(p) => p,
        Err(e) => return SyscallOutcome::err(e),
    };
    match ops.set_cwd(path) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_access(ops: &dyn SyscallHost, path_ptr: u64) -> SyscallOutcome {
    let mut buf = [0u8; MAX_PATH_LEN];
    let path = match read_user_path(ops, path_ptr, &mut buf) {
        Ok(p) => p,
        Err(e) => return SyscallOutcome::err(e),
    };
    match ops.open_file(
        path,
        OpenFlags {
            read: true,
            write: false,
            create: false,
            truncate: false,
            cloexec: false,
            nonblock: false,
            append: false,
        },
    ) {
        Ok(fd) => {
            let _ = ops.close_handle(fd);
            SyscallOutcome::ok(0)
        }
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_mkdir(ops: &dyn SyscallHost, path_ptr: u64) -> SyscallOutcome {
    let mut buf = [0u8; MAX_PATH_LEN];
    let path = match read_user_path(ops, path_ptr, &mut buf) {
        Ok(p) => p,
        Err(e) => return SyscallOutcome::err(e),
    };
    match ops.create_dir(path) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_rmdir(ops: &dyn SyscallHost, path_ptr: u64) -> SyscallOutcome {
    let mut buf = [0u8; MAX_PATH_LEN];
    let path = match read_user_path(ops, path_ptr, &mut buf) {
        Ok(p) => p,
        Err(e) => return SyscallOutcome::err(e),
    };
    match ops.remove_dir(path) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_unlink(ops: &dyn SyscallHost, path_ptr: u64) -> SyscallOutcome {
    let mut buf = [0u8; MAX_PATH_LEN];
    let path = match read_user_path(ops, path_ptr, &mut buf) {
        Ok(p) => p,
        Err(e) => return SyscallOutcome::err(e),
    };
    match ops.remove_file(path) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_rename(ops: &dyn SyscallHost, old_ptr: u64, new_ptr: u64) -> SyscallOutcome {
    let mut old_buf = [0u8; MAX_PATH_LEN];
    let mut new_buf = [0u8; MAX_PATH_LEN];
    let old_path = match read_user_path(ops, old_ptr, &mut old_buf) {
        Ok(p) => p,
        Err(e) => return SyscallOutcome::err(e),
    };
    let new_path = match read_user_path(ops, new_ptr, &mut new_buf) {
        Ok(p) => p,
        Err(e) => return SyscallOutcome::err(e),
    };
    match ops.rename_path(old_path, new_path) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_truncate(ops: &dyn SyscallHost, path_ptr: u64, len_raw: u64) -> SyscallOutcome {
    if (len_raw as i64) < 0 {
        return SyscallOutcome::err(EINVAL);
    }
    let mut buf = [0u8; MAX_PATH_LEN];
    let path = match read_user_path(ops, path_ptr, &mut buf) {
        Ok(p) => p,
        Err(e) => return SyscallOutcome::err(e),
    };
    match ops.truncate_path(path, len_raw) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_ftruncate(ops: &dyn SyscallHost, fd_raw: u64, len_raw: u64) -> SyscallOutcome {
    if (len_raw as i64) < 0 {
        return SyscallOutcome::err(EINVAL);
    }
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    match ops.truncate_handle(fd, len_raw) {
        Ok(()) => SyscallOutcome::ok(0),
        Err(HostError::PermissionDenied) => SyscallOutcome::err(EINVAL),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_dup(ops: &dyn SyscallHost, old_raw: u64) -> SyscallOutcome {
    let Some(old_fd) = parse_fd(old_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    match ops.dup_handle(old_fd) {
        Ok(new_fd) => SyscallOutcome::ok(u64::from(new_fd)),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_dup2(ops: &dyn SyscallHost, old_raw: u64, new_raw: u64) -> SyscallOutcome {
    let (Some(old_fd), Some(new_fd)) = (parse_fd(old_raw), parse_fd(new_raw)) else {
        return SyscallOutcome::err(EBADF);
    };
    match ops.dup_handle_to(old_fd, new_fd) {
        Ok(()) => SyscallOutcome::ok(u64::from(new_fd)),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_pipe(ops: &dyn SyscallHost) -> SyscallOutcome {
    match ops.create_pipe() {
        Ok((rfd, wfd)) => SyscallOutcome::ok_pair(u64::from(rfd), u64::from(wfd)),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_fcntl(ops: &dyn SyscallHost, fd_raw: u64, cmd: u64, arg: u64) -> SyscallOutcome {
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    match cmd {
        F_DUPFD | F_DUPFD_CLOEXEC => {
            let Ok(min_fd) = u32::try_from(arg) else {
                return SyscallOutcome::err(EINVAL);
            };
            if (min_fd as i32) < 0 {
                return SyscallOutcome::err(EINVAL);
            }
            match ops.dup_handle_from(fd, min_fd, cmd == F_DUPFD_CLOEXEC) {
                Ok(new_fd) => SyscallOutcome::ok(u64::from(new_fd)),
                Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
            }
        }
        F_GETFD => match ops.get_cloexec(fd) {
            Ok(true) => SyscallOutcome::ok(FD_CLOEXEC),
            Ok(false) => SyscallOutcome::ok(0),
            Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
        },
        F_SETFD => match ops.set_cloexec(fd, (arg & FD_CLOEXEC) != 0) {
            Ok(()) => SyscallOutcome::ok(0),
            Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
        },
        F_GETFL => match ops.get_handle_flags(fd) {
            Ok(fl) => {
                let mut out = match (fl.readable, fl.writable) {
                    (true, true) => O_RDWR,
                    (false, true) => O_WRONLY,
                    _ => O_RDONLY,
                };
                if fl.nonblock {
                    out |= O_NONBLOCK;
                }
                if fl.append {
                    out |= O_APPEND;
                }
                SyscallOutcome::ok(out)
            }
            Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
        },
        F_SETFL => match ops.set_handle_flags(
            fd,
            (arg & O_NONBLOCK) != 0,
            (arg & O_APPEND) != 0,
        ) {
            Ok(()) => SyscallOutcome::ok(0),
            Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
        },
        _ => SyscallOutcome::err(EINVAL),
    }
}

fn sys_ulock_wait(
    ops: &dyn SyscallHost,
    operation: u64,
    addr: u64,
    value: u64,
    timeout_us_raw: u64,
) -> SyscallOutcome {
    let opcode = (operation as u32) & 0xFF;
    let width = match opcode {
        UL_COMPARE_AND_WAIT | UL_COMPARE_AND_WAIT_SHARED => 4,
        UL_COMPARE_AND_WAIT64 | UL_COMPARE_AND_WAIT64_SHARED => 8,
        _ => return SyscallOutcome::err(EINVAL),
    };
    let expected = if width == 4 {
        u64::from(value as u32)
    } else {
        value
    };
    let timeout_us = timeout_us_raw as u32;
    let timeout_ns = if timeout_us == 0 {
        None
    } else {
        Some(u64::from(timeout_us).saturating_mul(1_000))
    };
    match ops.ulock_wait(width, addr, expected, timeout_ns) {
        Ok(_) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_ulock_wake(ops: &dyn SyscallHost, operation: u64, addr: u64) -> SyscallOutcome {
    let op32 = operation as u32;
    let opcode = op32 & 0xFF;
    let width = match opcode {
        UL_COMPARE_AND_WAIT | UL_COMPARE_AND_WAIT_SHARED => 4,
        UL_COMPARE_AND_WAIT64 | UL_COMPARE_AND_WAIT64_SHARED => 8,
        _ => return SyscallOutcome::err(EINVAL),
    };
    let wake_all = (op32 & ULF_WAKE_ALL) != 0;
    match ops.ulock_wake(width, addr, wake_all) {
        Ok(0) => SyscallOutcome::err(ENOENT),
        Ok(_) => SyscallOutcome::ok(0),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_getdirentries64(
    ops: &dyn SyscallHost,
    fd_raw: u64,
    buf_ptr: u64,
    bufsize_raw: u64,
    pos_ptr: u64,
) -> SyscallOutcome {
    let Some(fd) = parse_fd(fd_raw) else {
        return SyscallOutcome::err(EBADF);
    };
    if buf_ptr == 0 {
        return SyscallOutcome::err(EFAULT);
    }
    let Ok(bufsize) = usize::try_from(bufsize_raw) else {
        return SyscallOutcome::err(EINVAL);
    };
    if bufsize < 32 {
        return SyscallOutcome::err(EINVAL);
    }

    let mut written = 0usize;
    let mut seq = 1u64;
    let mut name_buf = [0u8; 255];

    while written + 280 <= bufsize || (written == 0 && bufsize >= 32) {
        let Some((nlen, is_dir)) = (match ops.next_dir_entry(fd, &mut name_buf) {
            Ok(v) => v,
            Err(e) => return SyscallOutcome::err(to_darwin_errno(e)),
        }) else {
            break;
        };

        let reclen = (21 + nlen + 1 + 7) & !7;
        if written + reclen > bufsize {
            break;
        }

        let mut rec = [0u8; 288];
        rec[0..8].copy_from_slice(&(seq + 1).to_le_bytes()); // d_ino
        rec[8..16].copy_from_slice(&seq.to_le_bytes());      // d_seekoff
        rec[16..18].copy_from_slice(&(reclen as u16).to_le_bytes()); // d_reclen
        rec[18..20].copy_from_slice(&(nlen as u16).to_le_bytes());   // d_namlen
        rec[20] = if is_dir { 4 } else { 8 };                        // DT_DIR=4, DT_REG=8
        rec[21..21 + nlen].copy_from_slice(&name_buf[..nlen]);
        rec[21 + nlen] = 0;

        let Some(dst) = buf_ptr.checked_add(written as u64) else {
            return SyscallOutcome::err(EFAULT);
        };
        if let Err(e) = ops.copy_to_user(dst, &rec[..reclen]) {
            return SyscallOutcome::err(to_darwin_errno(e));
        }

        written += reclen;
        seq += 1;
    }

    if pos_ptr != 0 {
        let _ = ops.copy_to_user(pos_ptr, &(written as u64).to_le_bytes());
    }
    SyscallOutcome::ok(written as u64)
}

fn sys_wait4(ops: &dyn SyscallHost, pid_raw: u64, status_ptr: u64) -> SyscallOutcome {
    let pid_i32 = pid_raw as i32;
    if pid_i32 <= 0 {
        return SyscallOutcome::err(ECHILD);
    }
    match ops.wait_process_ex(pid_i32 as u64) {
        Ok((reaped_pid, exit_code, term_sig)) => {
            if status_ptr != 0 {
                let wstatus: i32 = if term_sig != 0 {
                    i32::from(term_sig & 0x7F)
                } else {
                    (exit_code & 0xFF) << 8
                };
                if let Err(e) = ops.copy_to_user(status_ptr, &wstatus.to_le_bytes()) {
                    return SyscallOutcome::err(to_darwin_errno(e));
                }
            }
            SyscallOutcome::ok(reaped_pid)
        }
        Err(_) => SyscallOutcome::err(ECHILD),
    }
}

/// Darwin `struct kevent` (`xnu/bsd/sys/event.h` `#pragma pack(4)`: 32 bytes).
const DARWIN_KEVENT_BYTES: usize = 32;
const EV_RECEIPT: u16 = 0x0040;
const EV_ERROR: u16 = 0x4000;

#[inline]
fn encode_darwin_kevent(
    ident: u64,
    filter: i16,
    flags: u16,
    fflags: u32,
    data: i64,
    udata: u64,
) -> [u8; DARWIN_KEVENT_BYTES] {
    let mut raw = [0u8; DARWIN_KEVENT_BYTES];
    raw[0..8].copy_from_slice(&ident.to_le_bytes());
    raw[8..10].copy_from_slice(&filter.to_le_bytes());
    raw[10..12].copy_from_slice(&flags.to_le_bytes());
    raw[12..16].copy_from_slice(&fflags.to_le_bytes());
    raw[16..24].copy_from_slice(&data.to_le_bytes());
    raw[24..32].copy_from_slice(&udata.to_le_bytes());
    raw
}

fn sys_select(
    ops: &dyn SyscallHost,
    nfds_raw: u64,
    read_ptr: u64,
    write_ptr: u64,
    except_ptr: u64,
    tv_ptr: u64,
) -> SyscallOutcome {
    let nfds_i32 = nfds_raw as i32;
    if !(0..=1024).contains(&nfds_i32) {
        return SyscallOutcome::err(EINVAL);
    }
    let nfds = nfds_i32 as usize;
    let byte_len = nfds.div_ceil(32) * 4;

    let timeout_ns: Option<u64> = if tv_ptr == 0 {
        None
    } else {
        let mut tv = [0u8; 16];
        if let Err(e) = ops.copy_from_user(&mut tv, tv_ptr) {
            return SyscallOutcome::err(to_darwin_errno(e));
        }
        let sec = i64::from_le_bytes([tv[0], tv[1], tv[2], tv[3], tv[4], tv[5], tv[6], tv[7]]);
        let usec = i64::from_le_bytes([
            tv[8], tv[9], tv[10], tv[11], tv[12], tv[13], tv[14], tv[15],
        ]);
        if sec < 0 || !(0..1_000_000).contains(&usec) {
            return SyscallOutcome::err(EINVAL);
        }
        Some(
            (sec as u64)
                .saturating_mul(1_000_000_000)
                .saturating_add((usec as u64).saturating_mul(1000)),
        )
    };

    let mut r_in = [0u8; 128];
    let mut w_in = [0u8; 128];
    let mut e_in = [0u8; 128];
    if byte_len > 0 {
        if read_ptr != 0
            && let Err(e) = ops.copy_from_user(&mut r_in[..byte_len], read_ptr)
        {
            return SyscallOutcome::err(to_darwin_errno(e));
        }
        if write_ptr != 0
            && let Err(e) = ops.copy_from_user(&mut w_in[..byte_len], write_ptr)
        {
            return SyscallOutcome::err(to_darwin_errno(e));
        }
        if except_ptr != 0
            && let Err(e) = ops.copy_from_user(&mut e_in[..byte_len], except_ptr)
        {
            return SyscallOutcome::err(to_darwin_errno(e));
        }
    }

    let deadline = timeout_ns.map(|d| ops.monotonic_ns().saturating_add(d));
    loop {
        let mut r_out = [0u8; 128];
        let mut w_out = [0u8; 128];
        let e_out = [0u8; 128];
        let mut ready = 0u64;

        for fd in 0..nfds {
            let b_idx = fd / 8;
            let bit = 1u8 << (fd % 8);
            let want_r = read_ptr != 0 && (r_in[b_idx] & bit) != 0;
            let want_w = write_ptr != 0 && (w_in[b_idx] & bit) != 0;
            let want_e = except_ptr != 0 && (e_in[b_idx] & bit) != 0;
            if !want_r && !want_w && !want_e {
                continue;
            }
            let Ok((r, w)) = ops.poll_handle(fd as u32) else {
                return SyscallOutcome::err(EBADF);
            };
            if want_r && r {
                r_out[b_idx] |= bit;
                ready += 1;
            }
            if want_w && w {
                w_out[b_idx] |= bit;
                ready += 1;
            }
        }

        if ready > 0 {
            if byte_len > 0 {
                if read_ptr != 0
                    && let Err(e) = ops.copy_to_user(read_ptr, &r_out[..byte_len])
                {
                    return SyscallOutcome::err(to_darwin_errno(e));
                }
                if write_ptr != 0
                    && let Err(e) = ops.copy_to_user(write_ptr, &w_out[..byte_len])
                {
                    return SyscallOutcome::err(to_darwin_errno(e));
                }
                if except_ptr != 0
                    && let Err(e) = ops.copy_to_user(except_ptr, &e_out[..byte_len])
                {
                    return SyscallOutcome::err(to_darwin_errno(e));
                }
            }
            return SyscallOutcome::ok(ready);
        }

        if let Some(dl) = deadline
            && ops.monotonic_ns() >= dl
        {
            if byte_len > 0 {
                let zeros = [0u8; 128];
                if read_ptr != 0
                    && let Err(e) = ops.copy_to_user(read_ptr, &zeros[..byte_len])
                {
                    return SyscallOutcome::err(to_darwin_errno(e));
                }
                if write_ptr != 0
                    && let Err(e) = ops.copy_to_user(write_ptr, &zeros[..byte_len])
                {
                    return SyscallOutcome::err(to_darwin_errno(e));
                }
                if except_ptr != 0
                    && let Err(e) = ops.copy_to_user(except_ptr, &zeros[..byte_len])
                {
                    return SyscallOutcome::err(to_darwin_errno(e));
                }
            }
            return SyscallOutcome::ok(0);
        }
        ops.sleep_ns(2_000_000);
    }
}

fn sys_poll(ops: &dyn SyscallHost, ufds_ptr: u64, nfds_raw: u64, timeout_raw: u64) -> SyscallOutcome {
    const POLLIN: i16 = 0x0001;
    const POLLOUT: i16 = 0x0004;
    const POLLNVAL: i16 = 0x0020;

    let nfds = nfds_raw as u32 as usize;
    if nfds > 64 {
        return SyscallOutcome::err(EINVAL);
    }
    if nfds > 0 && ufds_ptr == 0 {
        return SyscallOutcome::err(EFAULT);
    }
    let mut fds = [(0i32, 0i16, 0i16); 64];
    for (i, slot) in fds.iter_mut().take(nfds).enumerate() {
        let mut raw = [0u8; 8];
        if let Err(e) = ops.copy_from_user(&mut raw, ufds_ptr + (i * 8) as u64) {
            return SyscallOutcome::err(to_darwin_errno(e));
        }
        *slot = (
            i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]),
            i16::from_le_bytes([raw[4], raw[5]]),
            0,
        );
    }
    let tmo_i32 = timeout_raw as i32;
    let deadline = if tmo_i32 < 0 {
        None
    } else {
        Some(
            ops.monotonic_ns()
                .saturating_add((tmo_i32 as u64).saturating_mul(1_000_000)),
        )
    };

    loop {
        let mut ready = 0u64;
        for slot in fds.iter_mut().take(nfds) {
            slot.2 = 0;
            if slot.0 < 0 {
                continue;
            }
            match ops.poll_handle(slot.0 as u32) {
                Ok((r, w)) => {
                    if r && (slot.1 & POLLIN) != 0 {
                        slot.2 |= POLLIN;
                    }
                    if w && (slot.1 & POLLOUT) != 0 {
                        slot.2 |= POLLOUT;
                    }
                }
                Err(_) => slot.2 = POLLNVAL,
            }
            if slot.2 != 0 {
                ready += 1;
            }
        }
        if ready > 0 || deadline.is_some_and(|dl| ops.monotonic_ns() >= dl) {
            for (i, &(fd, ev, rev)) in fds.iter().take(nfds).enumerate() {
                let mut raw = [0u8; 8];
                raw[0..4].copy_from_slice(&fd.to_le_bytes());
                raw[4..6].copy_from_slice(&ev.to_le_bytes());
                raw[6..8].copy_from_slice(&rev.to_le_bytes());
                if let Err(e) = ops.copy_to_user(ufds_ptr + (i * 8) as u64, &raw) {
                    return SyscallOutcome::err(to_darwin_errno(e));
                }
            }
            return SyscallOutcome::ok(ready);
        }
        ops.sleep_ns(2_000_000);
    }
}

fn sys_kqueue(ops: &dyn SyscallHost) -> SyscallOutcome {
    match ops.kqueue_create() {
        Ok(fd) => SyscallOutcome::ok(u64::from(fd)),
        Err(e) => SyscallOutcome::err(to_darwin_errno(e)),
    }
}

fn sys_kevent(
    ops: &dyn SyscallHost,
    kq_raw: u64,
    changelist_ptr: u64,
    nchanges_raw: u64,
    eventlist_ptr: u64,
    nevents_raw: u64,
    timeout_ptr: u64,
) -> SyscallOutcome {
    let kq = kq_raw as i32;
    if kq < 0 {
        return SyscallOutcome::err(EBADF);
    }
    let nchanges = nchanges_raw as i32;
    let nevents = nevents_raw as i32;
    if nchanges < 0 || nevents < 0 {
        return SyscallOutcome::err(EINVAL);
    }
    if (nchanges > 0 && changelist_ptr == 0) || (nevents > 0 && eventlist_ptr == 0) {
        return SyscallOutcome::err(EFAULT);
    }

    let timeout_ns: Option<u64> = if timeout_ptr == 0 {
        None
    } else {
        let mut ts = [0u8; 16];
        if let Err(e) = ops.copy_from_user(&mut ts, timeout_ptr) {
            return SyscallOutcome::err(to_darwin_errno(e));
        }
        let sec = i64::from_le_bytes([ts[0], ts[1], ts[2], ts[3], ts[4], ts[5], ts[6], ts[7]]);
        let nsec = i64::from_le_bytes([
            ts[8], ts[9], ts[10], ts[11], ts[12], ts[13], ts[14], ts[15],
        ]);
        if sec < 0 || !(0..1_000_000_000).contains(&nsec) {
            return SyscallOutcome::err(EINVAL);
        }
        Some(
            (sec as u64)
                .saturating_mul(1_000_000_000)
                .saturating_add(nsec as u64),
        )
    };

    let max_out = (nevents as usize).min(64);
    let mut out_idx = 0usize;

    for i in 0..(nchanges as usize).min(64) {
        let mut raw = [0u8; DARWIN_KEVENT_BYTES];
        let Some(src) = changelist_ptr.checked_add((i * DARWIN_KEVENT_BYTES) as u64) else {
            return SyscallOutcome::err(EFAULT);
        };
        if let Err(e) = ops.copy_from_user(&mut raw, src) {
            return SyscallOutcome::err(to_darwin_errno(e));
        }
        let ident = u64::from_le_bytes([
            raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
        ]);
        let filter = i16::from_le_bytes([raw[8], raw[9]]);
        let flags = u16::from_le_bytes([raw[10], raw[11]]);
        let fflags = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
        let udata = u64::from_le_bytes([
            raw[24], raw[25], raw[26], raw[27], raw[28], raw[29], raw[30], raw[31],
        ]);

        match ops.kqueue_change(kq as u32, ident, filter, flags, fflags, udata) {
            Ok(()) => {
                if (flags & EV_RECEIPT) != 0 && out_idx < max_out {
                    let rec = encode_darwin_kevent(ident, filter, EV_ERROR, 0, 0, udata);
                    let Some(dst) = eventlist_ptr.checked_add((out_idx * DARWIN_KEVENT_BYTES) as u64)
                    else {
                        return SyscallOutcome::err(EFAULT);
                    };
                    if let Err(e) = ops.copy_to_user(dst, &rec) {
                        return SyscallOutcome::err(to_darwin_errno(e));
                    }
                    out_idx += 1;
                }
            }
            Err(err) => {
                let err_no = to_darwin_errno(err);
                if out_idx < max_out {
                    let rec =
                        encode_darwin_kevent(ident, filter, EV_ERROR, 0, err_no as i64, udata);
                    let Some(dst) = eventlist_ptr.checked_add((out_idx * DARWIN_KEVENT_BYTES) as u64)
                    else {
                        return SyscallOutcome::err(EFAULT);
                    };
                    if let Err(e) = ops.copy_to_user(dst, &rec) {
                        return SyscallOutcome::err(to_darwin_errno(e));
                    }
                    out_idx += 1;
                } else {
                    return SyscallOutcome::err(err_no);
                }
            }
        }
    }

    if max_out == 0 || out_idx > 0 {
        return SyscallOutcome::ok(out_idx as u64);
    }

    let deadline = timeout_ns.map(|d| ops.monotonic_ns().saturating_add(d));
    let mut ready = [(0u64, 0i16, 0u64); 64];
    loop {
        let got = match ops.kqueue_collect(kq as u32, &mut ready[..max_out]) {
            Ok(n) => n,
            Err(e) => return SyscallOutcome::err(to_darwin_errno(e)),
        };
        if got > 0 {
            for (i, &(ident, filter, udata)) in ready[..got].iter().enumerate() {
                let ev = encode_darwin_kevent(ident, filter, 0, 0, 1, udata);
                let Some(dst) = eventlist_ptr.checked_add((i * DARWIN_KEVENT_BYTES) as u64) else {
                    return SyscallOutcome::err(EFAULT);
                };
                if let Err(e) = ops.copy_to_user(dst, &ev) {
                    return SyscallOutcome::err(to_darwin_errno(e));
                }
            }
            return SyscallOutcome::ok(got as u64);
        }
        if let Some(dl) = deadline
            && ops.monotonic_ns() >= dl
        {
            return SyscallOutcome::ok(0);
        }
        ops.sleep_ns(2_000_000);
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
        BSD_UNLINK => sys_unlink(ops, args[0]),
        BSD_CHDIR => sys_chdir(ops, args[0]),
        BSD_GETPID => SyscallOutcome::ok(ops.current_pid()),
        BSD_ACCESS => sys_access(ops, args[0]),
        BSD_DUP => sys_dup(ops, args[0]),
        BSD_PIPE => sys_pipe(ops),
        BSD_EXECVE => sys_execve(ops, args[0], args[1], args[2]),
        BSD_MSYNC => sys_msync(ops, args[0], args[1], args[2]),
        BSD_MUNMAP => sys_munmap(ops, args[0], args[1]),
        BSD_MPROTECT => sys_mprotect(ops, args[0], args[1], args[2]),
        BSD_DUP2 => sys_dup2(ops, args[0], args[1]),
        BSD_FCNTL | BSD_FCNTL_NOCANCEL => sys_fcntl(ops, args[0], args[1], args[2]),
        BSD_SELECT => sys_select(ops, args[0], args[1], args[2], args[3], args[4]),
        BSD_PREAD => sys_pread(ops, args[0], args[1], args[2], args[3]),
        BSD_PWRITE => sys_pwrite(ops, args[0], args[1], args[2], args[3]),
        BSD_MMAP => sys_mmap(ops, args[0], args[1], args[2], args[3], args[4], args[5]),
        BSD_LSEEK => sys_lseek(ops, args[0], args[1], args[2]),
        BSD_TRUNCATE => sys_truncate(ops, args[0], args[1]),
        BSD_FTRUNCATE => sys_ftruncate(ops, args[0], args[1]),
        BSD_POLL => sys_poll(ops, args[0], args[1], args[2]),
        BSD_STAT64 => sys_stat64(ops, args[0], args[1]),
        BSD_FSTAT64 => sys_fstat64(ops, args[0], args[1]),
        BSD_GETDIRENTRIES64 => sys_getdirentries64(ops, args[0], args[1], args[2], args[3]),
        BSD_KQUEUE => sys_kqueue(ops),
        BSD_KEVENT => sys_kevent(ops, args[0], args[1], args[2], args[3], args[4], args[5]),
        BSD_ULOCK_WAIT => sys_ulock_wait(ops, args[0], args[1], args[2], args[3]),
        BSD_ULOCK_WAKE => sys_ulock_wake(ops, args[0], args[1]),
        BSD_SOCKET => sys_socket(ops, args[0], args[1], args[2]),
        BSD_CONNECT => sys_connect(ops, args[0], args[1], args[2]),
        BSD_ACCEPT => sys_accept(ops, args[0], args[1], args[2]),
        BSD_BIND => sys_bind(ops, args[0], args[1], args[2]),
        BSD_LISTEN => sys_listen(ops, args[0], args[1]),
        BSD_RENAME => sys_rename(ops, args[0], args[1]),
        BSD_SENDTO => sys_sendto(ops, args[0], args[1], args[2], args[4], args[5]),
        BSD_MKDIR => sys_mkdir(ops, args[0]),
        BSD_RMDIR => sys_rmdir(ops, args[0]),
        BSD_RECVFROM => sys_recvfrom(ops, args[0], args[1], args[2], args[4], args[5]),
        _ => SyscallOutcome::err(ENOSYS),
    }
}
