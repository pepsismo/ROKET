use core::mem::{offset_of, size_of};

use crate::errno::{
    EACCES, EAGAIN, EBADF, EFAULT, EINVAL, ENOENT, ENOMEM, ENOSYS, ENOTTY, ERANGE, ESPIPE, ESRCH,
    to_neg_errno,
};
use crate::{
    HandleKind, HostError, MapPerms, OpenFlags, SeekWhence, SignalContext, SignalDisposition,
    SocketKind, SyscallHost,
};

const SYS_READ: u64 = 0;
const SYS_WRITE: u64 = 1;
const SYS_OPEN: u64 = 2;
const SYS_CLOSE: u64 = 3;
const SYS_STAT: u64 = 4;
const SYS_FSTAT: u64 = 5;
const SYS_LSTAT: u64 = 6;
const SYS_POLL: u64 = 7;
const SYS_LSEEK: u64 = 8;
const SYS_MMAP: u64 = 9;
const SYS_MPROTECT: u64 = 10;
const SYS_MUNMAP: u64 = 11;
const SYS_BRK: u64 = 12;
const SYS_RT_SIGACTION: u64 = 13;
const SYS_RT_SIGPROCMASK: u64 = 14;
const SYS_RT_SIGRETURN: u64 = 15;
const SYS_IOCTL: u64 = 16;
const SYS_PREAD64: u64 = 17;
const SYS_PWRITE64: u64 = 18;
const SYS_READV: u64 = 19;
const SYS_WRITEV: u64 = 20;
const SYS_ACCESS: u64 = 21;
const SYS_PIPE: u64 = 22;
const SYS_SELECT: u64 = 23;
const SYS_SCHED_YIELD: u64 = 24;
const SYS_MREMAP: u64 = 25;
const SYS_MSYNC: u64 = 26;
const SYS_MADVISE: u64 = 28;
const SYS_DUP: u64 = 32;
const SYS_DUP2: u64 = 33;
const SYS_NANOSLEEP: u64 = 35;
const SYS_GETPID: u64 = 39;
const SYS_SOCKET: u64 = 41;
const SYS_CONNECT: u64 = 42;
const SYS_ACCEPT: u64 = 43;
const SYS_SENDTO: u64 = 44;
const SYS_RECVFROM: u64 = 45;
const SYS_SHUTDOWN: u64 = 48;
const SYS_BIND: u64 = 49;
const SYS_LISTEN: u64 = 50;
const SYS_GETSOCKNAME: u64 = 51;
const SYS_GETPEERNAME: u64 = 52;
const SYS_CLONE: u64 = 56;
const SYS_FORK: u64 = 57;
const SYS_EXECVE: u64 = 59;
const SYS_EXIT: u64 = 60;
const SYS_WAIT4: u64 = 61;
const SYS_KILL: u64 = 62;
const SYS_UNAME: u64 = 63;
const SYS_FCNTL: u64 = 72;
const SYS_FLOCK: u64 = 73;
const SYS_FSYNC: u64 = 74;
const SYS_TRUNCATE: u64 = 76;
const SYS_FTRUNCATE: u64 = 77;
const SYS_GETCWD: u64 = 79;
const SYS_CHDIR: u64 = 80;
const SYS_RENAME: u64 = 82;
const SYS_MKDIR: u64 = 83;
const SYS_RMDIR: u64 = 84;
const SYS_UNLINK: u64 = 87;
const SYS_READLINK: u64 = 89;
const SYS_GETTIMEOFDAY: u64 = 96;
const SYS_GETRLIMIT: u64 = 97;
const SYS_SYSINFO: u64 = 99;
const SYS_GETUID: u64 = 102;
const SYS_GETGID: u64 = 104;
const SYS_GETEUID: u64 = 107;
const SYS_GETEGID: u64 = 108;
const SYS_SIGALTSTACK: u64 = 131;
const SYS_SCHED_SETSCHEDULER: u64 = 144;
const SYS_PRCTL: u64 = 157;
const SYS_ARCH_PRCTL: u64 = 158;
const SYS_GETTID: u64 = 186;
const SYS_TKILL: u64 = 200;
const SYS_FUTEX: u64 = 202;
const SYS_SCHED_SETAFFINITY: u64 = 203;
const SYS_SCHED_GETAFFINITY: u64 = 204;
const SYS_EPOLL_CREATE: u64 = 213;
const SYS_GETDENTS64: u64 = 217;
const SYS_SET_TID_ADDRESS: u64 = 218;
const SYS_CLOCK_GETTIME: u64 = 228;
const SYS_CLOCK_NANOSLEEP: u64 = 230;
const SYS_EXIT_GROUP: u64 = 231;
const SYS_EPOLL_WAIT: u64 = 232;
const SYS_EPOLL_CTL: u64 = 233;
const SYS_TGKILL: u64 = 234;
const SYS_OPENAT: u64 = 257;
const SYS_MKDIRAT: u64 = 258;
const SYS_NEWFSTATAT: u64 = 262;
const SYS_UNLINKAT: u64 = 263;
const SYS_RENAMEAT: u64 = 264;
const SYS_READLINKAT: u64 = 267;
const SYS_FACCESSAT: u64 = 269;
const SYS_PSELECT6: u64 = 270;
const SYS_PPOLL: u64 = 271;
const SYS_SET_ROBUST_LIST: u64 = 273;
const SYS_EPOLL_PWAIT: u64 = 281;
const SYS_EVENTFD: u64 = 284;
const SYS_TIMERFD_CREATE: u64 = 283;
const SYS_FALLOCATE: u64 = 285;
const SYS_TIMERFD_SETTIME: u64 = 286;
const SYS_TIMERFD_GETTIME: u64 = 287;
const SYS_INOTIFY_INIT: u64 = 253;
const SYS_INOTIFY_INIT1: u64 = 294;
const SYS_INOTIFY_ADD_WATCH: u64 = 254;
const SYS_INOTIFY_RM_WATCH: u64 = 255;
const TFD_CLOEXEC: u64 = 0x8_0000;
const TFD_NONBLOCK: u64 = 0x800;
const TFD_TIMER_ABSTIME: u64 = 0x1;
const IN_CLOEXEC: u64 = 0x8_0000;
const IN_NONBLOCK: u64 = 0x800;
const FUTEX_REQUEUE: u64 = 3;
const FUTEX_CMP_REQUEUE: u64 = 4;
const FUTEX_WAIT_BITSET: u64 = 9;
const FUTEX_WAKE_BITSET: u64 = 10;

const SYS_ACCEPT4: u64 = 288;
const SYS_SENDMSG: u64 = 46;
const SYS_RECVMSG: u64 = 47;
const SYS_SOCKETPAIR: u64 = 53;
const SYS_SETSOCKOPT: u64 = 54;
const SYS_GETSOCKOPT: u64 = 55;
const SYS_CHMOD: u64 = 90;
const SYS_FCHMOD: u64 = 91;
const SYS_CHOWN: u64 = 92;
const SYS_FCHOWN: u64 = 93;
const SYS_UMASK: u64 = 95;
const SYS_GETPPID: u64 = 110;
const SYS_GETPGRP: u64 = 111;
const SYS_SETSID: u64 = 112;
const SYS_MEMFD_CREATE: u64 = 319;
const AF_UNIX: u64 = 1;
const SOL_SOCKET: i32 = 1;
const SCM_RIGHTS: i32 = 1;
const SYS_EVENTFD2: u64 = 290;
const SYS_EPOLL_CREATE1: u64 = 291;
const SYS_DUP3: u64 = 292;
const SYS_PIPE2: u64 = 293;
const SYS_PRLIMIT64: u64 = 302;
const SYS_RENAMEAT2: u64 = 316;
const SYS_GETRANDOM: u64 = 318;
const SYS_RSEQ: u64 = 334;

const RENAME_NOREPLACE: u64 = 1;

// Linux `clone(2)` flags (`include/uapi/linux/sched.h`).
const CSIGNAL: u64 = 0x0000_00FF;
const CLONE_VM: u64 = 0x0000_0100;
const CLONE_FS: u64 = 0x0000_0200;
const CLONE_FILES: u64 = 0x0000_0400;
const CLONE_SIGHAND: u64 = 0x0000_0800;
const CLONE_VFORK: u64 = 0x0000_4000;
const CLONE_PARENT: u64 = 0x0000_8000;
const CLONE_THREAD: u64 = 0x0001_0000;
const CLONE_SYSVSEM: u64 = 0x0004_0000;
const CLONE_SETTLS: u64 = 0x0008_0000;
const CLONE_PARENT_SETTID: u64 = 0x0010_0000;
const CLONE_CHILD_CLEARTID: u64 = 0x0020_0000;
const CLONE_DETACHED: u64 = 0x0040_0000;
const CLONE_CHILD_SETTID: u64 = 0x0100_0000;
const CLONE_SUPPORTED_MASK: u64 = CSIGNAL
    | CLONE_VM
    | CLONE_FS
    | CLONE_FILES
    | CLONE_SIGHAND
    | CLONE_VFORK
    | CLONE_PARENT
    | CLONE_THREAD
    | CLONE_SYSVSEM
    | CLONE_SETTLS
    | CLONE_PARENT_SETTID
    | CLONE_CHILD_CLEARTID
    | CLONE_DETACHED
    | CLONE_CHILD_SETTID;

const AT_REMOVEDIR: u64 = 0x200;
const AT_EMPTY_PATH: u64 = 0x1000;

const SEEK_SET: u64 = 0;
const SEEK_CUR: u64 = 1;
const SEEK_END: u64 = 2;

const CLOCK_REALTIME: u64 = 0;
const CLOCK_MONOTONIC: u64 = 1;

const S_IFREG: u32 = 0o100644;
const S_IFDIR: u32 = 0o040755;
const S_IFCHR: u32 = 0o020666;
const S_IFIFO: u32 = 0o010666;
const S_IFSOCK: u32 = 0o140666;

const POLLIN: i16 = 0x0001;
const POLLOUT: i16 = 0x0004;
const POLLNVAL: i16 = 0x0020;

#[repr(C)]
#[derive(Clone, Copy)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

const _: () = assert!(size_of::<PollFd>() == 8);

/// Linux x86_64 `struct stat` (`arch/x86/include/uapi/asm/stat.h`).
#[repr(C)]
#[derive(Clone, Copy)]
struct Stat64 {
    st_dev: u64,
    st_ino: u64,
    st_nlink: u64,
    st_mode: u32,
    st_uid: u32,
    st_gid: u32,
    __pad0: u32,
    st_rdev: u64,
    st_size: i64,
    st_blksize: i64,
    st_blocks: i64,
    st_atime: u64,
    st_atime_nsec: u64,
    st_mtime: u64,
    st_mtime_nsec: u64,
    st_ctime: u64,
    st_ctime_nsec: u64,
    __unused: [i64; 3],
}

/// Linux `struct new_utsname` (`include/uapi/linux/utsname.h`).
#[repr(C)]
#[derive(Clone, Copy)]
struct NewUtsname {
    sysname: [u8; 65],
    nodename: [u8; 65],
    release: [u8; 65],
    version: [u8; 65],
    machine: [u8; 65],
    domainname: [u8; 65],
}

/// Linux `struct timespec` (64-bit).
#[repr(C)]
#[derive(Clone, Copy)]
struct Timespec64 {
    tv_sec: i64,
    tv_nsec: i64,
}

const _: () = assert!(size_of::<Stat64>() == 144);
const _: () = assert!(offset_of!(Stat64, st_mode) == 24);
const _: () = assert!(offset_of!(Stat64, st_size) == 48);
const _: () = assert!(size_of::<NewUtsname>() == 390);
const _: () = assert!(size_of::<Timespec64>() == 16);

const AT_FDCWD: i32 = -100;
const O_ACCMODE: u64 = 0x3;
const O_RDONLY: u64 = 0;
const O_WRONLY: u64 = 1;
const O_RDWR: u64 = 2;
const O_CREAT: u64 = 0x40;
const O_TRUNC: u64 = 0x200;
const O_APPEND: u64 = 0x400;
const O_NONBLOCK: u64 = 0x800;
const O_DIRECTORY: u64 = 0x10000;
const O_CLOEXEC: u64 = 0x80000;
const MAX_PATH_LEN: usize = 256;

const F_DUPFD: u64 = 0;
const F_GETFD: u64 = 1;
const F_SETFD: u64 = 2;
const F_GETFL: u64 = 3;
const F_SETFL: u64 = 4;
const F_DUPFD_CLOEXEC: u64 = 1030;
const FD_CLOEXEC: u64 = 1;

const FUTEX_WAIT: u64 = 0;
const FUTEX_WAKE: u64 = 1;
const FUTEX_PRIVATE_FLAG: u64 = 128;
const FUTEX_CLOCK_REALTIME: u64 = 256;

const DT_DIR: u8 = 4;
const DT_REG: u8 = 8;

const UIO_MAXIOV: usize = 1024;

/// Linux `struct iovec` (`include/uapi/linux/uio.h`).
#[repr(C)]
#[derive(Clone, Copy)]
struct IoVec {
    iov_base: u64,
    iov_len: u64,
}

const _: () = assert!(size_of::<IoVec>() == 16);
const _: () = assert!(offset_of!(IoVec, iov_base) == 0);
const _: () = assert!(offset_of!(IoVec, iov_len) == 8);

const PROT_READ: u64 = 0x1;
const PROT_WRITE: u64 = 0x2;
const PROT_EXEC: u64 = 0x4;

const MAP_SHARED: u64 = 0x01;
const MAP_PRIVATE: u64 = 0x02;
const MAP_FIXED: u64 = 0x10;
const MAP_ANONYMOUS: u64 = 0x20;

const MREMAP_MAYMOVE: u64 = 0x01;
const MREMAP_FIXED: u64 = 0x02;

const MS_ASYNC: u64 = 0x01;
const MS_INVALIDATE: u64 = 0x02;
const MS_SYNC: u64 = 0x04;

const ARCH_SET_FS: u64 = 0x1002;
const ARCH_GET_FS: u64 = 0x1003;

const PAGE_SIZE: usize = 4096;
const IO_CHUNK_SIZE: usize = 256;

fn parse_fd(fd_raw: u64) -> Option<u32> {
    let fd = u32::try_from(fd_raw).ok()?;
    if (fd as i32) < 0 { None } else { Some(fd) }
}

fn sys_read(ops: &dyn SyscallHost, fd_raw: u64, user_buf: u64, count_raw: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    let Ok(count) = usize::try_from(count_raw) else {
        return -EINVAL;
    };
    if count == 0 {
        return match ops.read_handle(fd, &mut []) {
            Ok(_) => 0,
            Err(err) => to_neg_errno(err),
        };
    }

    let is_stream = matches!(
        ops.stat_handle(fd).map(|s| s.kind),
        Ok(HandleKind::Pipe | HandleKind::Console | HandleKind::Socket)
    );
    if matches!(ops.stat_handle(fd).map(|s| s.kind), Ok(HandleKind::Other)) {
        let mut name_buf = [0u8; 256];
        match ops.fswatch_pop(fd, &mut name_buf) {
            Ok(Some((wd, mask, name_len))) => {
                let padded = if name_len == 0 {
                    0usize
                } else {
                    (name_len + 1 + 3) & !3usize
                };
                let total = 16usize + padded;
                if count < total {
                    return -EINVAL;
                }
                let mut ev = [0u8; 16 + 260];
                ev[0..4].copy_from_slice(&wd.to_le_bytes());
                ev[4..8].copy_from_slice(&mask.to_le_bytes());
                ev[8..12].copy_from_slice(&0u32.to_le_bytes());
                ev[12..16].copy_from_slice(&(padded as u32).to_le_bytes());
                if name_len > 0 {
                    ev[16..16 + name_len].copy_from_slice(&name_buf[..name_len]);
                }
                if let Err(err) = ops.copy_to_user(user_buf, &ev[..total]) {
                    return to_neg_errno(err);
                }
                return total as i64;
            }
            Ok(None) => return -EAGAIN,
            Err(HostError::NotSupported) => {}
            Err(err) => return to_neg_errno(err),
        }
    }
    let mut total_read: usize = 0;
    let mut chunk = [0u8; IO_CHUNK_SIZE];

    while total_read < count {
        let step = (count - total_read).min(IO_CHUNK_SIZE);
        match ops.read_handle(fd, &mut chunk[..step]) {
            Ok(0) => break,
            Ok(n) => {
                let Some(dst_addr) = user_buf.checked_add(total_read as u64) else {
                    return -EFAULT;
                };
                if let Err(err) = ops.copy_to_user(dst_addr, &chunk[..n]) {
                    return if total_read > 0 {
                        total_read as i64
                    } else {
                        to_neg_errno(err)
                    };
                }
                total_read = total_read.saturating_add(n);
                if is_stream || n < step {
                    break;
                }
            }
            Err(err) => {
                return if total_read > 0 {
                    total_read as i64
                } else {
                    to_neg_errno(err)
                };
            }
        }
    }

    total_read as i64
}

fn sys_write(ops: &dyn SyscallHost, fd_raw: u64, user_buf: u64, count_raw: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };

    let Ok(count) = usize::try_from(count_raw) else {
        return to_neg_errno(HostError::InvalidArgument);
    };

    if count == 0 {
        return match ops.write_handle(fd, &[]) {
            Ok(_) => 0,
            Err(err) => to_neg_errno(err),
        };
    }

    let mut total_written: usize = 0;
    let mut chunk = [0u8; IO_CHUNK_SIZE];

    while total_written < count {
        let step = (count - total_written).min(IO_CHUNK_SIZE);
        let Some(src_addr) = user_buf.checked_add(total_written as u64) else {
            return -EFAULT;
        };

        if let Err(err) = ops.copy_from_user(&mut chunk[..step], src_addr) {
            return if total_written > 0 {
                total_written as i64
            } else {
                to_neg_errno(err)
            };
        }

        match ops.write_handle(fd, &chunk[..step]) {
            Ok(0) => break,
            Ok(n) => {
                total_written = total_written.saturating_add(n);
                if n < step {
                    break;
                }
            }
            Err(err) => {
                return if total_written > 0 {
                    total_written as i64
                } else {
                    to_neg_errno(err)
                };
            }
        }
    }

    total_written as i64
}

fn sys_readv(ops: &dyn SyscallHost, fd_raw: u64, iov_ptr: u64, iovcnt_raw: u64) -> i64 {
    let Some(_fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    let iovcnt = match usize::try_from(iovcnt_raw) {
        Ok(n) if n <= UIO_MAXIOV => n,
        _ => return -EINVAL,
    };
    if iovcnt == 0 {
        return sys_read(ops, fd_raw, 0, 0);
    }

    let mut total: i64 = 0;
    let mut raw = [0u8; size_of::<IoVec>()];

    for i in 0..iovcnt {
        let Some(entry_off) = (i as u64).checked_mul(size_of::<IoVec>() as u64) else {
            return -EFAULT;
        };
        let Some(entry_addr) = iov_ptr.checked_add(entry_off) else {
            return -EFAULT;
        };
        if let Err(err) = ops.copy_from_user(&mut raw, entry_addr) {
            return if total > 0 { total } else { to_neg_errno(err) };
        }
        let iov_base = u64::from_le_bytes([
            raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
        ]);
        let iov_len = u64::from_le_bytes([
            raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15],
        ]);
        if iov_len == 0 {
            continue;
        }
        let n = sys_read(ops, fd_raw, iov_base, iov_len);
        if n < 0 {
            return if total > 0 { total } else { n };
        }
        total = total.saturating_add(n);
        if (n as u64) < iov_len {
            break;
        }
    }
    total
}

fn sys_writev(ops: &dyn SyscallHost, fd_raw: u64, iov_ptr: u64, iovcnt_raw: u64) -> i64 {
    let Some(_fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    let iovcnt = match usize::try_from(iovcnt_raw) {
        Ok(n) if n <= UIO_MAXIOV => n,
        _ => return -EINVAL,
    };
    if iovcnt == 0 {
        return sys_write(ops, fd_raw, 0, 0);
    }

    let mut total: i64 = 0;
    let mut raw = [0u8; size_of::<IoVec>()];

    for i in 0..iovcnt {
        let Some(entry_off) = (i as u64).checked_mul(size_of::<IoVec>() as u64) else {
            return -EFAULT;
        };
        let Some(entry_addr) = iov_ptr.checked_add(entry_off) else {
            return -EFAULT;
        };
        if let Err(err) = ops.copy_from_user(&mut raw, entry_addr) {
            return if total > 0 { total } else { to_neg_errno(err) };
        }
        let iov_base = u64::from_le_bytes([
            raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
        ]);
        let iov_len = u64::from_le_bytes([
            raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15],
        ]);
        if iov_len == 0 {
            continue;
        }
        let written = sys_write(ops, fd_raw, iov_base, iov_len);
        if written < 0 {
            return if total > 0 { total } else { written };
        }
        total = total.saturating_add(written);
        if (written as u64) < iov_len {
            break;
        }
    }

    total
}

fn sys_close(ops: &dyn SyscallHost, fd_raw: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    match ops.close_handle(fd) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_mmap(
    ops: &dyn SyscallHost,
    addr: u64,
    length: u64,
    prot: u64,
    flags: u64,
    fd_raw: u64,
    offset: u64,
) -> i64 {
    if length == 0 {
        return -EINVAL;
    }
    let is_shared = (flags & MAP_SHARED) != 0;
    let is_private = (flags & MAP_PRIVATE) != 0;
    if is_shared == is_private {
        return -EINVAL;
    }

    let write = (prot & PROT_WRITE) != 0;
    let exec = (prot & PROT_EXEC) != 0;
    if write && exec {
        return -EACCES;
    }

    let Some(aligned_len_u64) = length
        .checked_add((PAGE_SIZE - 1) as u64)
        .map(|v| v & !((PAGE_SIZE - 1) as u64))
    else {
        return -EINVAL;
    };
    let Ok(aligned_len) = usize::try_from(aligned_len_u64) else {
        return -EINVAL;
    };

    let fixed = (flags & MAP_FIXED) != 0;
    if fixed && (addr == 0 || (addr & ((PAGE_SIZE - 1) as u64)) != 0) {
        return -EINVAL;
    }
    let hint = if addr == 0 { None } else { Some(addr) };
    let perms = MapPerms {
        read: (prot & PROT_READ) != 0,
        write,
        exec,
    };

    if (flags & MAP_ANONYMOUS) != 0 {
        return match ops.map_anonymous(hint, aligned_len, perms, fixed) {
            Ok(mapped_addr) => mapped_addr as i64,
            Err(err) => to_neg_errno(err),
        };
    }

    if (offset & ((PAGE_SIZE - 1) as u64)) != 0 || (offset as i64) < 0 {
        return -EINVAL;
    }
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    match ops.map_file(hint, aligned_len, perms, fixed, fd, offset, is_shared) {
        Ok(mapped_addr) => mapped_addr as i64,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_msync(ops: &dyn SyscallHost, addr: u64, length: u64, flags: u64) -> i64 {
    if (addr & ((PAGE_SIZE - 1) as u64)) != 0 {
        return -EINVAL;
    }
    if (flags & !(MS_ASYNC | MS_INVALIDATE | MS_SYNC)) != 0
        || (flags & (MS_ASYNC | MS_SYNC)) == (MS_ASYNC | MS_SYNC)
    {
        return -EINVAL;
    }
    if length == 0 {
        return 0;
    }
    let Some(aligned_len_u64) = length
        .checked_add((PAGE_SIZE - 1) as u64)
        .map(|v| v & !((PAGE_SIZE - 1) as u64))
    else {
        return -EINVAL;
    };
    let Ok(aligned_len) = usize::try_from(aligned_len_u64) else {
        return -EINVAL;
    };
    match ops.sync_memory(addr, aligned_len) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_mremap(
    ops: &dyn SyscallHost,
    old_addr: u64,
    old_size: u64,
    new_size: u64,
    flags: u64,
    new_addr: u64,
) -> i64 {
    if (old_addr & ((PAGE_SIZE - 1) as u64)) != 0 || old_size == 0 || new_size == 0 {
        return -EINVAL;
    }
    if (flags & !(MREMAP_MAYMOVE | MREMAP_FIXED)) != 0 {
        return -EINVAL;
    }
    let may_move = (flags & MREMAP_MAYMOVE) != 0;
    let is_fixed = (flags & MREMAP_FIXED) != 0;
    if is_fixed && (!may_move || new_addr == 0 || (new_addr & ((PAGE_SIZE - 1) as u64)) != 0) {
        return -EINVAL;
    }
    let (Some(old_aligned), Some(new_aligned)) = (
        old_size
            .checked_add((PAGE_SIZE - 1) as u64)
            .map(|v| v & !((PAGE_SIZE - 1) as u64)),
        new_size
            .checked_add((PAGE_SIZE - 1) as u64)
            .map(|v| v & !((PAGE_SIZE - 1) as u64)),
    ) else {
        return -EINVAL;
    };
    let (Ok(old_len), Ok(new_len)) = (usize::try_from(old_aligned), usize::try_from(new_aligned))
    else {
        return -EINVAL;
    };
    let fixed_target = if is_fixed { Some(new_addr) } else { None };
    match ops.remap_memory(old_addr, old_len, new_len, may_move, fixed_target) {
        Ok(va) => va as i64,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_pread64(ops: &dyn SyscallHost, fd_raw: u64, user_buf: u64, count_raw: u64, pos_raw: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    if (pos_raw as i64) < 0 {
        return -EINVAL;
    }
    let Ok(count) = usize::try_from(count_raw) else {
        return -EINVAL;
    };
    if count == 0 {
        return match ops.pread_handle(fd, pos_raw, &mut []) {
            Ok(_) => 0,
            Err(HostError::NotSupported) => -ESPIPE,
            Err(err) => to_neg_errno(err),
        };
    }
    let mut total_read = 0usize;
    let mut chunk = [0u8; IO_CHUNK_SIZE];
    while total_read < count {
        let step = (count - total_read).min(IO_CHUNK_SIZE);
        let Some(cur_pos) = pos_raw.checked_add(total_read as u64) else {
            return if total_read > 0 { total_read as i64 } else { -EINVAL };
        };
        match ops.pread_handle(fd, cur_pos, &mut chunk[..step]) {
            Ok(0) => break,
            Ok(n) => {
                let Some(dst_addr) = user_buf.checked_add(total_read as u64) else {
                    return -EFAULT;
                };
                if let Err(err) = ops.copy_to_user(dst_addr, &chunk[..n]) {
                    return if total_read > 0 {
                        total_read as i64
                    } else {
                        to_neg_errno(err)
                    };
                }
                total_read += n;
                if n < step {
                    break;
                }
            }
            Err(HostError::NotSupported) => return -ESPIPE,
            Err(err) => {
                return if total_read > 0 {
                    total_read as i64
                } else {
                    to_neg_errno(err)
                };
            }
        }
    }
    total_read as i64
}

fn sys_pwrite64(ops: &dyn SyscallHost, fd_raw: u64, user_buf: u64, count_raw: u64, pos_raw: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    if (pos_raw as i64) < 0 {
        return -EINVAL;
    }
    let Ok(count) = usize::try_from(count_raw) else {
        return -EINVAL;
    };
    if count == 0 {
        return match ops.pwrite_handle(fd, pos_raw, &[]) {
            Ok(_) => 0,
            Err(HostError::NotSupported) => -ESPIPE,
            Err(err) => to_neg_errno(err),
        };
    }
    let mut total_written = 0usize;
    let mut chunk = [0u8; IO_CHUNK_SIZE];
    while total_written < count {
        let step = (count - total_written).min(IO_CHUNK_SIZE);
        let Some(src_addr) = user_buf.checked_add(total_written as u64) else {
            return -EFAULT;
        };
        let Some(cur_pos) = pos_raw.checked_add(total_written as u64) else {
            return if total_written > 0 { total_written as i64 } else { -EINVAL };
        };
        if let Err(err) = ops.copy_from_user(&mut chunk[..step], src_addr) {
            return if total_written > 0 {
                total_written as i64
            } else {
                to_neg_errno(err)
            };
        }
        match ops.pwrite_handle(fd, cur_pos, &chunk[..step]) {
            Ok(0) => break,
            Ok(n) => {
                total_written += n;
                if n < step {
                    break;
                }
            }
            Err(HostError::NotSupported) => return -ESPIPE,
            Err(err) => {
                return if total_written > 0 {
                    total_written as i64
                } else {
                    to_neg_errno(err)
                };
            }
        }
    }
    total_written as i64
}

fn sys_munmap(ops: &dyn SyscallHost, addr: u64, length: u64) -> i64 {
    if length == 0 || (addr & ((PAGE_SIZE - 1) as u64)) != 0 {
        return -EINVAL;
    }
    let Some(aligned_len_u64) = length
        .checked_add((PAGE_SIZE - 1) as u64)
        .map(|v| v & !((PAGE_SIZE - 1) as u64))
    else {
        return -EINVAL;
    };
    let Ok(aligned_len) = usize::try_from(aligned_len_u64) else {
        return -EINVAL;
    };
    match ops.unmap_memory(addr, aligned_len) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_arch_prctl(ops: &dyn SyscallHost, code: u64, addr: u64) -> i64 {
    match code {
        ARCH_SET_FS => match ops.set_tls_base(addr) {
            Ok(()) => 0,
            Err(err) => to_neg_errno(err),
        },
        ARCH_GET_FS => {
            let fs = ops.get_tls_base().to_le_bytes();
            match ops.copy_to_user(addr, &fs) {
                Ok(()) => 0,
                Err(err) => to_neg_errno(err),
            }
        }
        _ => -EINVAL,
    }
}

fn sys_openat(ops: &dyn SyscallHost, dirfd_raw: u64, path_ptr: u64, flags: u64) -> i64 {
    let acc = flags & O_ACCMODE;
    let (read, write) = match acc {
        O_RDONLY => (true, false),
        O_WRONLY => (false, true),
        O_RDWR => (true, true),
        _ => return -EINVAL,
    };

    let mut buf = [0u8; MAX_PATH_LEN];
    let len = match copy_user_cstr(ops, path_ptr, &mut buf) {
        Ok(n) if n > 0 => n,
        Ok(_) => return -EINVAL,
        Err(e) => return e,
    };

    let Ok(path) = core::str::from_utf8(&buf[..len]) else {
        return -EINVAL;
    };

    let dirfd = dirfd_raw as i32;
    if !path.starts_with('/') && dirfd != AT_FDCWD {
        return -EBADF;
    }

    let open_flags = OpenFlags {
        read,
        write,
        create: (flags & O_CREAT) != 0,
        truncate: (flags & O_TRUNC) != 0,
        directory: (flags & O_DIRECTORY) != 0,
        cloexec: (flags & O_CLOEXEC) != 0,
        nonblock: (flags & O_NONBLOCK) != 0,
        append: (flags & O_APPEND) != 0,
    };

    match ops.open_file(path, open_flags) {
        Ok(fd) => i64::from(fd),
        Err(err) => to_neg_errno(err),
    }
}

fn sys_mkdirat(ops: &dyn SyscallHost, dirfd_raw: u64, path_ptr: u64) -> i64 {
    let mut buf = [0u8; MAX_PATH_LEN];
    let len = match copy_user_cstr(ops, path_ptr, &mut buf) {
        Ok(n) if n > 0 => n,
        Ok(_) => return -EINVAL,
        Err(e) => return e,
    };
    let Ok(path) = core::str::from_utf8(&buf[..len]) else {
        return -EINVAL;
    };
    let dirfd = dirfd_raw as i32;
    if !path.starts_with('/') && dirfd != AT_FDCWD {
        return -EBADF;
    }
    match ops.create_dir(path) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_unlinkat(ops: &dyn SyscallHost, dirfd_raw: u64, path_ptr: u64, flags: u64) -> i64 {
    if (flags & !AT_REMOVEDIR) != 0 {
        return -EINVAL;
    }
    let mut buf = [0u8; MAX_PATH_LEN];
    let len = match copy_user_cstr(ops, path_ptr, &mut buf) {
        Ok(n) if n > 0 => n,
        Ok(_) => return -EINVAL,
        Err(e) => return e,
    };
    let Ok(path) = core::str::from_utf8(&buf[..len]) else {
        return -EINVAL;
    };
    let dirfd = dirfd_raw as i32;
    if !path.starts_with('/') && dirfd != AT_FDCWD {
        return -EBADF;
    }
    let res = if (flags & AT_REMOVEDIR) != 0 {
        ops.remove_dir(path)
    } else {
        ops.remove_file(path)
    };
    match res {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_dup(ops: &dyn SyscallHost, old_raw: u64) -> i64 {
    let Some(old_fd) = parse_fd(old_raw) else {
        return -EBADF;
    };
    match ops.dup_handle(old_fd) {
        Ok(new_fd) => i64::from(new_fd),
        Err(err) => to_neg_errno(err),
    }
}

fn write_uts_field(dst: &mut [u8; 65], s: &[u8]) {
    let n = s.len().min(64);
    dst[..n].copy_from_slice(&s[..n]);
}

fn sys_fstat(ops: &dyn SyscallHost, fd_raw: u64, stat_ptr: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    let meta = match ops.stat_handle(fd) {
        Ok(m) => m,
        Err(err) => return to_neg_errno(err),
    };
    let mode = match meta.kind {
        HandleKind::File => S_IFREG,
        HandleKind::Directory => S_IFDIR,
        HandleKind::Console => S_IFCHR,
        HandleKind::Pipe => S_IFIFO,
        HandleKind::Socket => S_IFSOCK,
        HandleKind::Other => S_IFREG,
    };
    let ino = if meta.kind == HandleKind::File && meta.size > 0 {
        meta.size.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (meta.size << 3) ^ 1
    } else {
        u64::from(fd) + 1
    };
    let st = Stat64 {
        st_dev: 1,
        st_ino: ino,
        st_nlink: 1,
        st_mode: mode,
        st_uid: 0,
        st_gid: 0,
        __pad0: 0,
        st_rdev: 0,
        st_size: meta.size as i64,
        st_blksize: 4096,
        st_blocks: ((meta.size + 511) / 512) as i64,
        st_atime: 0,
        st_atime_nsec: 0,
        st_mtime: 0,
        st_mtime_nsec: 0,
        st_ctime: 0,
        st_ctime_nsec: 0,
        __unused: [0; 3],
    };
    // SAFETY: `Stat64` is `#[repr(C)]` with all fields initialized (including padding).
    let bytes = unsafe {
        core::slice::from_raw_parts((&st as *const Stat64) as *const u8, size_of::<Stat64>())
    };
    match ops.copy_to_user(stat_ptr, bytes) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_lseek(ops: &dyn SyscallHost, fd_raw: u64, offset_raw: u64, whence_raw: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    let offset = offset_raw as i64;
    let whence = match whence_raw {
        SEEK_SET => {
            if offset < 0 {
                return -EINVAL;
            }
            SeekWhence::Start(offset as u64)
        }
        SEEK_CUR => SeekWhence::Current(offset),
        SEEK_END => SeekWhence::End(offset),
        _ => return -EINVAL,
    };
    match ops.seek_handle(fd, whence) {
        Ok(pos) => pos as i64,
        Err(HostError::NotSupported) => -ESPIPE,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_dup2(ops: &dyn SyscallHost, old_raw: u64, new_raw: u64) -> i64 {
    let Some(old_fd) = parse_fd(old_raw) else {
        return -EBADF;
    };
    let Some(new_fd) = parse_fd(new_raw) else {
        return -EBADF;
    };
    match ops.dup_handle_to(old_fd, new_fd) {
        Ok(()) => i64::from(new_fd),
        Err(err) => to_neg_errno(err),
    }
}

fn sys_dup3(ops: &dyn SyscallHost, old_raw: u64, new_raw: u64, flags: u64) -> i64 {
    if (flags & !O_CLOEXEC) != 0 {
        return -EINVAL;
    }
    let Some(old_fd) = parse_fd(old_raw) else {
        return -EBADF;
    };
    let Some(new_fd) = parse_fd(new_raw) else {
        return -EBADF;
    };
    if old_fd == new_fd {
        return -EINVAL;
    }
    match ops.dup_handle_to_with_flags(old_fd, new_fd, (flags & O_CLOEXEC) != 0) {
        Ok(()) => i64::from(new_fd),
        Err(err) => to_neg_errno(err),
    }
}

fn sys_fcntl(ops: &dyn SyscallHost, fd_raw: u64, cmd: u64, arg: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    match cmd {
        F_DUPFD | F_DUPFD_CLOEXEC => {
            let Ok(min_fd) = u32::try_from(arg) else {
                return -EINVAL;
            };
            if (min_fd as i32) < 0 {
                return -EINVAL;
            }
            match ops.dup_handle_from(fd, min_fd, cmd == F_DUPFD_CLOEXEC) {
                Ok(new_fd) => i64::from(new_fd),
                Err(err) => to_neg_errno(err),
            }
        }
        F_GETFD => match ops.get_cloexec(fd) {
            Ok(true) => FD_CLOEXEC as i64,
            Ok(false) => 0,
            Err(err) => to_neg_errno(err),
        },
        F_SETFD => match ops.set_cloexec(fd, (arg & FD_CLOEXEC) != 0) {
            Ok(()) => 0,
            Err(err) => to_neg_errno(err),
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
                out as i64
            }
            Err(err) => to_neg_errno(err),
        },
        F_SETFL => match ops.set_handle_flags(
            fd,
            (arg & O_NONBLOCK) != 0,
            (arg & O_APPEND) != 0,
        ) {
            Ok(()) => 0,
            Err(err) => to_neg_errno(err),
        },
        _ => -EINVAL,
    }
}

fn sys_timerfd_create(ops: &dyn SyscallHost, _clockid: u64, flags: u64) -> i64 {
    let cloexec = (flags & TFD_CLOEXEC) != 0;
    let nonblock = (flags & TFD_NONBLOCK) != 0;
    match ops.create_timer(cloexec, nonblock) {
        Ok(fd) => fd as i64,
        Err(err) => to_neg_errno(err),
    }
}

fn read_itimerspec(ops: &dyn SyscallHost, ptr: u64) -> Result<(u64, u64), i64> {
    let mut raw = [0u8; 32];
    ops.copy_from_user(&mut raw, ptr).map_err(to_neg_errno)?;
    let parse_ts = |off: usize| -> Result<u64, i64> {
        let sec = i64::from_le_bytes([
            raw[off],
            raw[off + 1],
            raw[off + 2],
            raw[off + 3],
            raw[off + 4],
            raw[off + 5],
            raw[off + 6],
            raw[off + 7],
        ]);
        let nsec = i64::from_le_bytes([
            raw[off + 8],
            raw[off + 9],
            raw[off + 10],
            raw[off + 11],
            raw[off + 12],
            raw[off + 13],
            raw[off + 14],
            raw[off + 15],
        ]);
        if sec < 0 || !(0..1_000_000_000).contains(&nsec) {
            return Err(-EINVAL);
        }
        Ok((sec as u64)
            .saturating_mul(1_000_000_000)
            .saturating_add(nsec as u64))
    };
    let interval_ns = parse_ts(0)?;
    let value_ns = parse_ts(16)?;
    Ok((value_ns, interval_ns))
}

fn write_itimerspec(ops: &dyn SyscallHost, ptr: u64, value_ns: u64, interval_ns: u64) -> Result<(), i64> {
    if ptr == 0 {
        return Ok(());
    }
    let mut raw = [0u8; 32];
    let put_ts = |dst: &mut [u8], ns: u64| {
        let sec = (ns / 1_000_000_000) as i64;
        let rem = (ns % 1_000_000_000) as i64;
        dst[0..8].copy_from_slice(&sec.to_le_bytes());
        dst[8..16].copy_from_slice(&rem.to_le_bytes());
    };
    put_ts(&mut raw[0..16], interval_ns);
    put_ts(&mut raw[16..32], value_ns);
    ops.copy_to_user(ptr, &raw).map_err(to_neg_errno)
}

fn sys_timerfd_settime(
    ops: &dyn SyscallHost,
    fd_raw: u64,
    flags: u64,
    new_ptr: u64,
    old_ptr: u64,
) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    if new_ptr == 0 {
        return -EFAULT;
    }
    let (value_ns, interval_ns) = match read_itimerspec(ops, new_ptr) {
        Ok(v) => v,
        Err(rc) => return rc,
    };
    let abstime = (flags & TFD_TIMER_ABSTIME) != 0;
    match ops.timer_set(fd, abstime, value_ns, interval_ns) {
        Ok((old_val, old_int)) => {
            if let Err(rc) = write_itimerspec(ops, old_ptr, old_val, old_int) {
                return rc;
            }
            0
        }
        Err(err) => to_neg_errno(err),
    }
}

fn sys_timerfd_gettime(ops: &dyn SyscallHost, fd_raw: u64, curr_ptr: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    if curr_ptr == 0 {
        return -EFAULT;
    }
    match ops.timer_get(fd) {
        Ok((val, int)) => match write_itimerspec(ops, curr_ptr, val, int) {
            Ok(()) => 0,
            Err(rc) => rc,
        },
        Err(err) => to_neg_errno(err),
    }
}

fn sys_inotify_init1(ops: &dyn SyscallHost, flags: u64) -> i64 {
    let cloexec = (flags & IN_CLOEXEC) != 0;
    let nonblock = (flags & IN_NONBLOCK) != 0;
    match ops.create_fswatch(cloexec, nonblock) {
        Ok(fd) => fd as i64,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_inotify_add_watch(ops: &dyn SyscallHost, fd_raw: u64, path_ptr: u64, mask: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    let mut path_buf = [0u8; MAX_PATH_LEN];
    let path_len = match copy_user_cstr(ops, path_ptr, &mut path_buf) {
        Ok(n) => n,
        Err(rc) => return rc,
    };
    let Ok(path) = core::str::from_utf8(&path_buf[..path_len]) else {
        return -EINVAL;
    };
    match ops.fswatch_add(fd, path, mask as u32) {
        Ok(wd) => wd as i64,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_inotify_rm_watch(ops: &dyn SyscallHost, fd_raw: u64, wd_raw: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    match ops.fswatch_rm(fd, wd_raw as i32) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_futex(
    ops: &dyn SyscallHost,
    uaddr: u64,
    futex_op: u64,
    val_raw: u64,
    timeout_ptr: u64,
    uaddr2: u64,
    val3: u64,
) -> i64 {
    let cmd = (futex_op & 0xFFFF_FFFF) & !(FUTEX_PRIVATE_FLAG | FUTEX_CLOCK_REALTIME);
    match cmd {
        FUTEX_WAIT | FUTEX_WAIT_BITSET => {
            let timeout_ns = if timeout_ptr == 0 {
                None
            } else {
                let mut raw = [0u8; size_of::<Timespec64>()];
                if let Err(err) = ops.copy_from_user(&mut raw, timeout_ptr) {
                    return to_neg_errno(err);
                }
                let sec = i64::from_le_bytes([
                    raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
                ]);
                let nsec = i64::from_le_bytes([
                    raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15],
                ]);
                if sec < 0 || !(0..1_000_000_000).contains(&nsec) {
                    return -EINVAL;
                }
                Some(
                    (sec as u64)
                        .saturating_mul(1_000_000_000)
                        .saturating_add(nsec as u64),
                )
            };
            let bitset = if cmd == FUTEX_WAIT_BITSET {
                val3 as u32
            } else {
                u32::MAX
            };
            match ops.futex_wait_bitset(uaddr, val_raw as u32, timeout_ns, bitset) {
                Ok(true) => 0,
                Ok(false) => -EAGAIN,
                Err(err) => to_neg_errno(err),
            }
        }
        FUTEX_WAKE | FUTEX_WAKE_BITSET => {
            let max_wake = (val_raw as i32).max(0) as usize;
            let bitset = if cmd == FUTEX_WAKE_BITSET {
                val3 as u32
            } else {
                u32::MAX
            };
            match ops.futex_wake_bitset(uaddr, max_wake, bitset) {
                Ok(woken) => woken as i64,
                Err(err) => to_neg_errno(err),
            }
        }
        FUTEX_REQUEUE | FUTEX_CMP_REQUEUE => {
            let max_wake = (val_raw as i32).max(0) as usize;
            let max_requeue = (timeout_ptr as i32).max(0) as usize;
            let cmp = if cmd == FUTEX_CMP_REQUEUE {
                Some(val3 as u32)
            } else {
                None
            };
            match ops.futex_requeue(uaddr, uaddr2, max_wake, max_requeue, cmp) {
                Ok(woken) => woken as i64,
                Err(err) => to_neg_errno(err),
            }
        }
        _ => -ENOSYS,
    }
}

fn sys_uname(ops: &dyn SyscallHost, buf_ptr: u64) -> i64 {
    let mut uts = NewUtsname {
        sysname: [0; 65],
        nodename: [0; 65],
        release: [0; 65],
        version: [0; 65],
        machine: [0; 65],
        domainname: [0; 65],
    };
    write_uts_field(&mut uts.sysname, b"Linux");
    write_uts_field(&mut uts.nodename, b"roket");
    write_uts_field(&mut uts.release, b"6.6.0-roket");
    write_uts_field(&mut uts.version, b"#1 SMP");
    write_uts_field(&mut uts.machine, b"x86_64");
    write_uts_field(&mut uts.domainname, b"(none)");
    // SAFETY: `NewUtsname` is `#[repr(C)]` byte arrays with zero uninitialized padding.
    let bytes = unsafe {
        core::slice::from_raw_parts(
            (&uts as *const NewUtsname) as *const u8,
            size_of::<NewUtsname>(),
        )
    };
    match ops.copy_to_user(buf_ptr, bytes) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_getcwd(ops: &dyn SyscallHost, buf_ptr: u64, size: u64) -> i64 {
    if size < 2 {
        return -ERANGE;
    }
    let mut kbuf = [0u8; MAX_PATH_LEN];
    let len = match ops.get_cwd(&mut kbuf) {
        Ok(n) => n,
        Err(err) => return to_neg_errno(err),
    };
    let needed = len + 1;
    if (needed as u64) > size || needed > kbuf.len() {
        return -ERANGE;
    }
    kbuf[len] = 0;
    match ops.copy_to_user(buf_ptr, &kbuf[..needed]) {
        Ok(()) => needed as i64,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_chdir(ops: &dyn SyscallHost, path_ptr: u64) -> i64 {
    let mut buf = [0u8; MAX_PATH_LEN];
    let len = match copy_user_cstr(ops, path_ptr, &mut buf) {
        Ok(n) if n > 0 => n,
        Ok(_) => return -EINVAL,
        Err(e) => return e,
    };
    let Ok(path) = core::str::from_utf8(&buf[..len]) else {
        return -EINVAL;
    };
    match ops.set_cwd(path) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_clock_gettime(ops: &dyn SyscallHost, clk_id: u64, tp_ptr: u64) -> i64 {
    if clk_id != CLOCK_REALTIME && clk_id != CLOCK_MONOTONIC {
        return -EINVAL;
    }
    let ns = ops.monotonic_ns();
    let ts = Timespec64 {
        tv_sec: (ns / 1_000_000_000) as i64,
        tv_nsec: (ns % 1_000_000_000) as i64,
    };
    // SAFETY: `Timespec64` is `#[repr(C)]` with two initialized `i64` fields.
    let bytes = unsafe {
        core::slice::from_raw_parts(
            (&ts as *const Timespec64) as *const u8,
            size_of::<Timespec64>(),
        )
    };
    match ops.copy_to_user(tp_ptr, bytes) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_pipe2(ops: &dyn SyscallHost, pipefd_ptr: u64, flags: u64) -> i64 {
    if (flags & !(O_CLOEXEC | O_NONBLOCK)) != 0 {
        return -EINVAL;
    }
    let (rfd, wfd) =
        match ops.create_pipe((flags & O_CLOEXEC) != 0, (flags & O_NONBLOCK) != 0) {
            Ok(pair) => pair,
            Err(err) => return to_neg_errno(err),
        };
    let mut raw = [0u8; 8];
    raw[0..4].copy_from_slice(&(rfd as i32).to_le_bytes());
    raw[4..8].copy_from_slice(&(wfd as i32).to_le_bytes());
    match ops.copy_to_user(pipefd_ptr, &raw) {
        Ok(()) => 0,
        Err(err) => {
            let _ = ops.close_handle(rfd);
            let _ = ops.close_handle(wfd);
            to_neg_errno(err)
        }
    }
}

fn sys_getrandom(ops: &dyn SyscallHost, buf_ptr: u64, buflen_raw: u64) -> i64 {
    let Ok(buflen) = usize::try_from(buflen_raw) else {
        return -EINVAL;
    };
    if buflen == 0 {
        return 0;
    }
    let mut written = 0usize;
    let mut chunk = [0u8; IO_CHUNK_SIZE];
    while written < buflen {
        let step = (buflen - written).min(IO_CHUNK_SIZE);
        ops.fill_random(&mut chunk[..step]);
        let Some(dst) = buf_ptr.checked_add(written as u64) else {
            return -EFAULT;
        };
        if let Err(err) = ops.copy_to_user(dst, &chunk[..step]) {
            return if written > 0 {
                written as i64
            } else {
                to_neg_errno(err)
            };
        }
        written += step;
    }
    written as i64
}

fn sys_mprotect(ops: &dyn SyscallHost, addr: u64, len: u64, prot: u64) -> i64 {
    if (addr & ((PAGE_SIZE - 1) as u64)) != 0 {
        return -EINVAL;
    }
    if len == 0 {
        return 0;
    }
    let write = (prot & PROT_WRITE) != 0;
    let exec = (prot & PROT_EXEC) != 0;
    if write && exec {
        return -EACCES;
    }
    let Some(aligned_len_u64) = len
        .checked_add((PAGE_SIZE - 1) as u64)
        .map(|v| v & !((PAGE_SIZE - 1) as u64))
    else {
        return -EINVAL;
    };
    let Ok(aligned_len) = usize::try_from(aligned_len_u64) else {
        return -EINVAL;
    };
    let perms = MapPerms {
        read: (prot & PROT_READ) != 0,
        write,
        exec,
    };
    match ops.protect_memory(addr, aligned_len, perms) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_fork(ops: &dyn SyscallHost) -> i64 {
    match ops.fork_process() {
        Ok(child_pid) => child_pid as i64,
        Err(err) => to_neg_errno(err),
    }
}

/// Linux `x86_64` `sys_clone` (`RAX = 56`):
/// `(clone_flags = RDI, newsp = RSI, parent_tidptr = RDX, child_tidptr = R10, tls = R8)`
/// (`X86_64` does NOT select `CLONE_BACKWARDS`; verified in `linux/kernel/fork.c:2961`).
fn sys_clone(
    ops: &dyn SyscallHost,
    flags: u64,
    newsp: u64,
    parent_tidptr: u64,
    child_tidptr: u64,
    tls: u64,
) -> i64 {
    const USER_MAX: u64 = 0x0000_7FFF_FFFF_FFFF;

    if (flags & !CLONE_SUPPORTED_MASK) != 0 {
        return -EINVAL;
    }
    if (flags & CLONE_THREAD) != 0 && (flags & CLONE_SIGHAND) == 0 {
        return -EINVAL;
    }
    if (flags & CLONE_SIGHAND) != 0 && (flags & CLONE_VM) == 0 {
        return -EINVAL;
    }

    let tls_opt = if (flags & CLONE_SETTLS) != 0 {
        if tls > USER_MAX {
            return -EFAULT;
        }
        Some(tls)
    } else {
        None
    };

    let parent_set_tid = if (flags & CLONE_PARENT_SETTID) != 0 {
        let mut probe = [0u8; 4];
        if parent_tidptr == 0 || ops.copy_from_user(&mut probe, parent_tidptr).is_err() {
            return -EFAULT;
        }
        Some(parent_tidptr)
    } else {
        None
    };

    let child_set_tid = if (flags & CLONE_CHILD_SETTID) != 0 {
        let mut probe = [0u8; 4];
        if child_tidptr == 0 || ops.copy_from_user(&mut probe, child_tidptr).is_err() {
            return -EFAULT;
        }
        Some(child_tidptr)
    } else {
        None
    };

    let clear_tid = if (flags & CLONE_CHILD_CLEARTID) != 0 {
        child_tidptr
    } else {
        0
    };

    if (flags & CLONE_THREAD) != 0 {
        if newsp == 0 {
            return -EINVAL;
        }
        if newsp > USER_MAX {
            return -EFAULT;
        }
        match ops.spawn_thread(newsp, tls_opt, clear_tid, parent_set_tid, child_set_tid) {
            Ok(tid) => tid as i64,
            Err(err) => to_neg_errno(err),
        }
    } else {
        if newsp > USER_MAX {
            return -EFAULT;
        }
        let newsp_opt = if newsp != 0 { Some(newsp) } else { None };
        match ops.fork_process_ex(
            newsp_opt,
            tls_opt,
            clear_tid,
            parent_set_tid,
            child_set_tid,
        ) {
            Ok(pid) => pid as i64,
            Err(err) => to_neg_errno(err),
        }
    }
}

fn copy_user_cstr(ops: &dyn SyscallHost, ptr: u64, out: &mut [u8]) -> Result<usize, i64> {
    if ptr == 0 {
        return Err(-EFAULT);
    }
    let mut len = 0usize;
    while len < out.len() {
        let Some(addr) = ptr.checked_add(len as u64) else {
            return Err(-EFAULT);
        };
        let mut byte = [0u8; 1];
        if let Err(err) = ops.copy_from_user(&mut byte, addr) {
            return Err(to_neg_errno(err));
        }
        if byte[0] == 0 {
            return Ok(len);
        }
        out[len] = byte[0];
        len += 1;
    }
    Err(-EINVAL)
}

fn sys_execve(ops: &dyn SyscallHost, path_ptr: u64, argv_ptr: u64, envp_ptr: u64) -> i64 {
    let mut path_buf = [0u8; MAX_PATH_LEN];
    let path_len = match copy_user_cstr(ops, path_ptr, &mut path_buf) {
        Ok(n) if n > 0 => n,
        Ok(_) => return -EINVAL,
        Err(e) => return e,
    };
    let Ok(path) = core::str::from_utf8(&path_buf[..path_len]) else {
        return -EINVAL;
    };

    // Copy up to 16 argv strings from user space (128 bytes each).
    let mut arg_storage = [[0u8; 128]; 16];
    let mut arg_lens = [0usize; 16];
    let mut argc = 0usize;

    if argv_ptr != 0 {
        for i in 0..16usize {
            let Some(slot_addr) = argv_ptr.checked_add((i * 8) as u64) else {
                return -EFAULT;
            };
            let mut raw = [0u8; 8];
            if let Err(err) = ops.copy_from_user(&mut raw, slot_addr) {
                return to_neg_errno(err);
            }
            let str_ptr = u64::from_le_bytes(raw);
            if str_ptr == 0 {
                break;
            }
            match copy_user_cstr(ops, str_ptr, &mut arg_storage[i]) {
                Ok(n) => {
                    arg_lens[i] = n;
                    argc += 1;
                }
                Err(e) => return e,
            }
        }
    }

    let mut arg_refs: [&str; 16] = [""; 16];
    if argc == 0 {
        arg_refs[0] = path;
        argc = 1;
    } else {
        for i in 0..argc {
            let Ok(s) = core::str::from_utf8(&arg_storage[i][..arg_lens[i]]) else {
                return -EINVAL;
            };
            arg_refs[i] = s;
        }
    }

    // Copy up to 12 envp `KEY=VALUE` strings from user space (128 bytes each).
    let mut env_storage = [[0u8; 128]; 12];
    let mut env_lens = [0usize; 12];
    let mut envc = 0usize;
    if envp_ptr != 0 {
        for i in 0..12usize {
            let Some(slot_addr) = envp_ptr.checked_add((i * 8) as u64) else {
                return -EFAULT;
            };
            let mut raw = [0u8; 8];
            if let Err(err) = ops.copy_from_user(&mut raw, slot_addr) {
                return to_neg_errno(err);
            }
            let str_ptr = u64::from_le_bytes(raw);
            if str_ptr == 0 {
                break;
            }
            match copy_user_cstr(ops, str_ptr, &mut env_storage[i]) {
                Ok(n) => {
                    env_lens[i] = n;
                    envc += 1;
                }
                Err(e) => return e,
            }
        }
    }
    let mut env_refs: [&str; 12] = [""; 12];
    for i in 0..envc {
        let Ok(s) = core::str::from_utf8(&env_storage[i][..env_lens[i]]) else {
            return -EINVAL;
        };
        env_refs[i] = s;
    }

    match ops.exec_path(path, &arg_refs[..argc], &env_refs[..envc]) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_wait4(ops: &dyn SyscallHost, pid_raw: u64, wstatus_ptr: u64, options_raw: u64) -> i64 {
    let pid = pid_raw as i64;
    if pid <= 0 {
        return -EINVAL;
    }
    let wnohang = (options_raw & 1 /* WNOHANG */) != 0;
    let res = if wnohang {
        match ops.try_wait_process_ex(pid as u64) {
            Ok(Some(v)) => Ok(v),
            Ok(None) => return 0,
            Err(e) => Err(e),
        }
    } else {
        ops.wait_process_ex(pid as u64)
    };
    match res {
        Ok((waited_pid, exit_code, term_sig)) => {
            if wstatus_ptr != 0 {
                let wstatus: i32 = if term_sig != 0 {
                    i32::from(term_sig & 0x7F)
                } else {
                    (exit_code & 0xFF) << 8
                };
                if let Err(err) = ops.copy_to_user(wstatus_ptr, &wstatus.to_le_bytes()) {
                    return to_neg_errno(err);
                }
            }
            waited_pid as i64
        }
        Err(err) => to_neg_errno(err),
    }
}

const FBIOGET_VSCREENINFO: u64 = 0x4600;
const FBIOGET_FSCREENINFO: u64 = 0x4602;
const FBIOPAN_DISPLAY: u64 = 0x4606;
const FBIO_WAITFORVSYNC: u64 = 0x4004_4620;
const FB_TYPE_PACKED_PIXELS: u32 = 0;
const FB_VISUAL_TRUECOLOR: u32 = 2;

/// Linux `struct fb_fix_screeninfo` (`include/uapi/linux/fb.h`, 80 bytes on LP64 x86_64).
#[repr(C)]
#[derive(Clone, Copy)]
struct FbFixScreenInfo {
    id: [u8; 16],
    smem_start: u64,
    smem_len: u32,
    type_: u32,
    type_aux: u32,
    visual: u32,
    xpanstep: u16,
    ypanstep: u16,
    ywrapstep: u16,
    _pad0: u16,
    line_length: u32,
    _pad1: u32,
    mmio_start: u64,
    mmio_len: u32,
    accel: u32,
    capabilities: u16,
    reserved: [u16; 2],
    _pad2: u16,
}

const _: () = assert!(size_of::<FbFixScreenInfo>() == 80);
const _: () = assert!(offset_of!(FbFixScreenInfo, smem_start) == 16);
const _: () = assert!(offset_of!(FbFixScreenInfo, smem_len) == 24);
const _: () = assert!(offset_of!(FbFixScreenInfo, visual) == 36);
const _: () = assert!(offset_of!(FbFixScreenInfo, line_length) == 48);
const _: () = assert!(offset_of!(FbFixScreenInfo, mmio_start) == 56);
const _: () = assert!(offset_of!(FbFixScreenInfo, capabilities) == 72);

// TTY ioctls (`include/uapi/asm-generic/ioctls.h` & `termbits.h`).
const TCGETS: u64 = 0x5401;
const TCSETS: u64 = 0x5402;
const TCSETSW: u64 = 0x5403;
const TCSETSF: u64 = 0x5404;
const TIOCGWINSZ: u64 = 0x5413;
const TIOCSWINSZ: u64 = 0x5414;
const TIOCGPTN: u64 = 0x8004_5430;
const TIOCSPTLCK: u64 = 0x4004_5431;
const TC_ECHO: u32 = 0x8;
const TC_ICANON: u32 = 0x2;
const TC_VTIME: usize = 5;
const TC_VMIN: usize = 6;

/// Linux kernel `struct termios` (`include/uapi/asm-generic/termbits.h`, 36 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
struct KernelTermios {
    c_iflag: u32,
    c_oflag: u32,
    c_cflag: u32,
    c_lflag: u32,
    c_line: u8,
    c_cc: [u8; 19],
}

/// Linux `struct winsize` (`include/uapi/asm-generic/termios.h`, 8 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
struct WinSize {
    ws_row: u16,
    ws_col: u16,
    ws_xpixel: u16,
    ws_ypixel: u16,
}

/// Linux x86_64 `struct timeval` (16 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
struct Timeval64 {
    tv_sec: i64,
    tv_usec: i64,
}

/// Linux x86_64 `struct sysinfo` (`include/uapi/linux/sysinfo.h`, 112 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
struct Sysinfo64 {
    uptime: i64,
    loads: [u64; 3],
    totalram: u64,
    freeram: u64,
    sharedram: u64,
    bufferram: u64,
    totalswap: u64,
    freeswap: u64,
    procs: u16,
    pad: u16,
    _align_high: u32,
    totalhigh: u64,
    freehigh: u64,
    mem_unit: u32,
    _f: [u8; 4],
}

/// Linux x86_64 `stack_t` (`include/uapi/asm-generic/signal.h`, 24 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
struct StackT64 {
    ss_sp: u64,
    ss_flags: i32,
    _pad: u32,
    ss_size: u64,
}

const _: () = assert!(size_of::<KernelTermios>() == 36);
const _: () = assert!(offset_of!(KernelTermios, c_lflag) == 12);
const _: () = assert!(offset_of!(KernelTermios, c_cc) == 17);
const _: () = assert!(size_of::<WinSize>() == 8);
const _: () = assert!(size_of::<Timeval64>() == 16);
const _: () = assert!(size_of::<Sysinfo64>() == 112);
const _: () = assert!(offset_of!(Sysinfo64, totalram) == 32);
const _: () = assert!(offset_of!(Sysinfo64, freeram) == 40);
const _: () = assert!(offset_of!(Sysinfo64, procs) == 80);
const _: () = assert!(offset_of!(Sysinfo64, mem_unit) == 104);
const _: () = assert!(size_of::<StackT64>() == 24);
const _: () = assert!(offset_of!(StackT64, ss_flags) == 8);
const _: () = assert!(offset_of!(StackT64, ss_size) == 16);

const AF_INET: u64 = 2;
const SOCK_TYPE_MASK: u64 = 0xF;
const SOCK_STREAM: u64 = 1;
const SOCK_DGRAM: u64 = 2;
const SOCK_NONBLOCK: u64 = 0x800;
const SOCK_CLOEXEC: u64 = 0x80000;
const IPPROTO_ICMP: u64 = 1;
const IPPROTO_TCP: u64 = 6;
const IPPROTO_UDP: u64 = 17;
const SOCKADDR_IN_LEN: usize = 16;
const MAX_DGRAM: usize = 1500;
const SHUT_RD: u64 = 0;
const SHUT_WR: u64 = 1;
const SHUT_RDWR: u64 = 2;

fn read_sockaddr_in(ops: &dyn SyscallHost, addr_ptr: u64, addr_len: u64) -> Result<([u8; 4], u16), i64> {
    if addr_ptr == 0 || (addr_len as usize) < SOCKADDR_IN_LEN {
        return Err(-EINVAL);
    }
    let mut raw = [0u8; SOCKADDR_IN_LEN];
    ops.copy_from_user(&mut raw, addr_ptr).map_err(to_neg_errno)?;
    if u16::from_le_bytes([raw[0], raw[1]]) as u64 != AF_INET {
        return Err(-EINVAL);
    }
    let port = u16::from_be_bytes([raw[2], raw[3]]);
    Ok(([raw[4], raw[5], raw[6], raw[7]], port))
}

fn sys_socket(ops: &dyn SyscallHost, domain: u64, ty: u64, proto: u64) -> i64 {
    if domain == AF_UNIX {
        if (ty & SOCK_TYPE_MASK) != SOCK_STREAM {
            return -EINVAL;
        }
        return match ops.socket_create(SocketKind::UnixStream) {
            Ok(fd) => {
                if (ty & SOCK_CLOEXEC) != 0 {
                    let _ = ops.set_cloexec(fd, true);
                }
                if (ty & SOCK_NONBLOCK) != 0 {
                    let _ = ops.set_handle_flags(fd, true, false);
                }
                i64::from(fd)
            }
            Err(err) => to_neg_errno(err),
        };
    }
    if domain != AF_INET {
        return -EINVAL;
    }
    let kind = match (ty & SOCK_TYPE_MASK, proto) {
        (SOCK_STREAM, 0 | IPPROTO_TCP) => SocketKind::Tcp,
        (SOCK_DGRAM, 0 | IPPROTO_UDP) => SocketKind::Udp,
        (SOCK_DGRAM, IPPROTO_ICMP) => SocketKind::Icmp,
        _ => return -EINVAL,
    };
    match ops.socket_create(kind) {
        Ok(fd) => i64::from(fd),
        Err(err) => to_neg_errno(err),
    }
}

fn read_sockaddr_un_path(ops: &dyn SyscallHost, addr_ptr: u64, addr_len: u64) -> Result<[u8; 108], i64> {
    if addr_ptr == 0 || addr_len < 3 {
        return Err(-EINVAL);
    }
    let mut raw = [0u8; 110];
    let to_read = (addr_len as usize).min(110);
    ops.copy_from_user(&mut raw[..to_read], addr_ptr)
        .map_err(to_neg_errno)?;
    let mut path = [0u8; 108];
    let plen = to_read.saturating_sub(2);
    path[..plen].copy_from_slice(&raw[2..2 + plen]);
    Ok(path)
}

fn peek_sa_family(ops: &dyn SyscallHost, addr_ptr: u64, addr_len: u64) -> Result<u16, i64> {
    if addr_ptr == 0 || addr_len < 2 {
        return Err(-EINVAL);
    }
    let mut fam = [0u8; 2];
    ops.copy_from_user(&mut fam, addr_ptr).map_err(to_neg_errno)?;
    Ok(u16::from_le_bytes(fam))
}

fn sys_connect(ops: &dyn SyscallHost, fd_raw: u64, addr_ptr: u64, addr_len: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    if peek_sa_family(ops, addr_ptr, addr_len) == Ok(AF_UNIX as u16) {
        let path_bytes = match read_sockaddr_un_path(ops, addr_ptr, addr_len) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let end = path_bytes.iter().position(|&b| b == 0).unwrap_or(path_bytes.len());
        let Ok(path) = core::str::from_utf8(&path_bytes[..end]) else {
            return -EINVAL;
        };
        return match ops.unix_connect(fd, path) {
            Ok(()) => 0,
            Err(err) => to_neg_errno(err),
        };
    }
    let (ip, port) = match read_sockaddr_in(ops, addr_ptr, addr_len) {
        Ok(v) => v,
        Err(e) => return e,
    };
    match ops.socket_connect(fd, ip, port) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_bind(ops: &dyn SyscallHost, fd_raw: u64, addr_ptr: u64, addr_len: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    if peek_sa_family(ops, addr_ptr, addr_len) == Ok(AF_UNIX as u16) {
        let path_bytes = match read_sockaddr_un_path(ops, addr_ptr, addr_len) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let end = path_bytes.iter().position(|&b| b == 0).unwrap_or(path_bytes.len());
        let Ok(path) = core::str::from_utf8(&path_bytes[..end]) else {
            return -EINVAL;
        };
        return match ops.unix_bind(fd, path) {
            Ok(()) => 0,
            Err(err) => to_neg_errno(err),
        };
    }
    let (_ip, port) = match read_sockaddr_in(ops, addr_ptr, addr_len) {
        Ok(v) => v,
        Err(e) => return e,
    };
    match ops.socket_bind(fd, port) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MsgHdr64 {
    msg_name: u64,
    msg_namelen: u32,
    _pad0: u32,
    msg_iov: u64,
    msg_iovlen: u64,
    msg_control: u64,
    msg_controllen: u64,
    msg_flags: i32,
    _pad1: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CMsgHdr64 {
    cmsg_len: u64,
    cmsg_level: i32,
    cmsg_type: i32,
}

const _: () = assert!(size_of::<MsgHdr64>() == 56);
const _: () = assert!(offset_of!(MsgHdr64, msg_iov) == 16);
const _: () = assert!(offset_of!(MsgHdr64, msg_iovlen) == 24);
const _: () = assert!(offset_of!(MsgHdr64, msg_control) == 32);
const _: () = assert!(offset_of!(MsgHdr64, msg_controllen) == 40);
const _: () = assert!(size_of::<CMsgHdr64>() == 16);
const _: () = assert!(offset_of!(CMsgHdr64, cmsg_level) == 8);
const _: () = assert!(offset_of!(CMsgHdr64, cmsg_type) == 12);

fn sys_getsockopt(
    ops: &dyn SyscallHost,
    fd_raw: u64,
    level: u64,
    optname: u64,
    optval_ptr: u64,
    optlen_ptr: u64,
) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    if ops.stat_handle(fd).is_err() {
        return -EBADF;
    }
    if optval_ptr == 0 || optlen_ptr == 0 {
        return -EFAULT;
    }
    let mut len_raw = [0u8; 4];
    if let Err(err) = ops.copy_from_user(&mut len_raw, optlen_ptr) {
        return to_neg_errno(err);
    }
    let cap = u32::from_le_bytes(len_raw) as usize;
    const SO_TYPE: u64 = 3;
    const SO_ERROR: u64 = 4;
    const SO_PEERCRED: u64 = 17;
    if level == SOL_SOCKET as u64 {
        match optname {
            SO_TYPE => {
                if cap < 4 {
                    return -EINVAL;
                }
                if let Err(err) = ops.copy_to_user(optval_ptr, &1u32.to_le_bytes()) {
                    return to_neg_errno(err);
                }
                let _ = ops.copy_to_user(optlen_ptr, &4u32.to_le_bytes());
                return 0;
            }
            SO_ERROR => {
                if cap < 4 {
                    return -EINVAL;
                }
                if let Err(err) = ops.copy_to_user(optval_ptr, &0u32.to_le_bytes()) {
                    return to_neg_errno(err);
                }
                let _ = ops.copy_to_user(optlen_ptr, &4u32.to_le_bytes());
                return 0;
            }
            SO_PEERCRED => {
                if cap < 12 {
                    return -EINVAL;
                }
                let mut cred = [0u8; 12];
                cred[0..4].copy_from_slice(&(ops.current_pid() as i32).to_le_bytes());
                cred[4..8].copy_from_slice(&0u32.to_le_bytes());
                cred[8..12].copy_from_slice(&0u32.to_le_bytes());
                if let Err(err) = ops.copy_to_user(optval_ptr, &cred) {
                    return to_neg_errno(err);
                }
                let _ = ops.copy_to_user(optlen_ptr, &12u32.to_le_bytes());
                return 0;
            }
            _ => {}
        }
    }
    const ENOPROTOOPT: i64 = 92;
    -ENOPROTOOPT
}

fn sys_socketpair(ops: &dyn SyscallHost, domain: u64, ty: u64, _proto: u64, sv_ptr: u64) -> i64 {
    if domain != AF_UNIX || (ty & SOCK_TYPE_MASK) != SOCK_STREAM {
        return -EINVAL;
    }
    if sv_ptr == 0 {
        return -EFAULT;
    }
    let cloexec = (ty & SOCK_CLOEXEC) != 0;
    let nonblock = (ty & SOCK_NONBLOCK) != 0;
    let (fd0, fd1) = match ops.unix_socketpair(cloexec, nonblock) {
        Ok(pair) => pair,
        Err(err) => return to_neg_errno(err),
    };
    let mut out = [0u8; 8];
    out[0..4].copy_from_slice(&(fd0 as i32).to_le_bytes());
    out[4..8].copy_from_slice(&(fd1 as i32).to_le_bytes());
    if let Err(err) = ops.copy_to_user(sv_ptr, &out) {
        let _ = ops.close_handle(fd0);
        let _ = ops.close_handle(fd1);
        return to_neg_errno(err);
    }
    0
}

fn sys_sendmsg(ops: &dyn SyscallHost, fd_raw: u64, msg_ptr: u64, _flags: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    if msg_ptr == 0 {
        return -EFAULT;
    }
    let mut raw_hdr = [0u8; size_of::<MsgHdr64>()];
    if let Err(err) = ops.copy_from_user(&mut raw_hdr, msg_ptr) {
        return to_neg_errno(err);
    }
    // SAFETY: `raw_hdr` is 56 bytes (`MsgHdr64`).
    let mh = unsafe { core::ptr::read_unaligned(raw_hdr.as_ptr() as *const MsgHdr64) };

    let mut data = [0u8; 4096];
    let mut data_len = 0usize;
    let iov_count = (mh.msg_iovlen as usize).min(16);
    for i in 0..iov_count {
        let mut iov = [0u8; 16];
        if ops
            .copy_from_user(&mut iov, mh.msg_iov.wrapping_add((i * 16) as u64))
            .is_err()
        {
            return -EFAULT;
        }
        let base = u64::from_le_bytes([iov[0], iov[1], iov[2], iov[3], iov[4], iov[5], iov[6], iov[7]]);
        let len = u64::from_le_bytes([iov[8], iov[9], iov[10], iov[11], iov[12], iov[13], iov[14], iov[15]]) as usize;
        let step = len.min(data.len().saturating_sub(data_len));
        if step > 0 {
            if ops.copy_from_user(&mut data[data_len..data_len + step], base).is_err() {
                return -EFAULT;
            }
            data_len += step;
        }
    }

    let mut fds = [0u32; 8];
    let mut nfds = 0usize;
    if mh.msg_control != 0 && mh.msg_controllen >= size_of::<CMsgHdr64>() as u64 {
        let mut cbuf = [0u8; 128];
        let clen = (mh.msg_controllen as usize).min(cbuf.len());
        if ops.copy_from_user(&mut cbuf[..clen], mh.msg_control).is_err() {
            return -EFAULT;
        }
        let mut off = 0usize;
        while off + size_of::<CMsgHdr64>() <= clen {
            // SAFETY: Bounds checked above.
            let ch = unsafe {
                core::ptr::read_unaligned(cbuf.as_ptr().add(off) as *const CMsgHdr64)
            };
            let item_len = ch.cmsg_len as usize;
            if item_len < size_of::<CMsgHdr64>() || off + item_len > clen {
                break;
            }
            if ch.cmsg_level == SOL_SOCKET && ch.cmsg_type == SCM_RIGHTS {
                let fd_bytes = item_len - size_of::<CMsgHdr64>();
                let cnt = (fd_bytes / 4).min(fds.len().saturating_sub(nfds));
                for k in 0..cnt {
                    let pos = off + size_of::<CMsgHdr64>() + k * 4;
                    let fd_i32 = i32::from_le_bytes([
                        cbuf[pos],
                        cbuf[pos + 1],
                        cbuf[pos + 2],
                        cbuf[pos + 3],
                    ]);
                    if fd_i32 >= 0 {
                        fds[nfds] = fd_i32 as u32;
                        nfds += 1;
                    }
                }
            }
            off += (item_len + 7) & !7;
        }
    }

    match ops.unix_sendmsg(fd, &data[..data_len], &fds[..nfds]) {
        Ok(n) => n as i64,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_recvmsg(ops: &dyn SyscallHost, fd_raw: u64, msg_ptr: u64, flags: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    if msg_ptr == 0 {
        return -EFAULT;
    }
    let mut raw_hdr = [0u8; size_of::<MsgHdr64>()];
    if let Err(err) = ops.copy_from_user(&mut raw_hdr, msg_ptr) {
        return to_neg_errno(err);
    }
    // SAFETY: `raw_hdr` is 56 bytes (`MsgHdr64`).
    let mh = unsafe { core::ptr::read_unaligned(raw_hdr.as_ptr() as *const MsgHdr64) };
    let nonblock = (flags & 0x40 /* MSG_DONTWAIT */) != 0;

    let mut iovs = [(0u64, 0usize); 16];
    let iov_count = (mh.msg_iovlen as usize).min(16);
    let mut total_iov_len = 0usize;
    for i in 0..iov_count {
        let mut iov = [0u8; 16];
        if ops
            .copy_from_user(&mut iov, mh.msg_iov.wrapping_add((i * 16) as u64))
            .is_err()
        {
            return -EFAULT;
        }
        let base = u64::from_le_bytes([iov[0], iov[1], iov[2], iov[3], iov[4], iov[5], iov[6], iov[7]]);
        let len = u64::from_le_bytes([iov[8], iov[9], iov[10], iov[11], iov[12], iov[13], iov[14], iov[15]]) as usize;
        iovs[i] = (base, len);
        total_iov_len = total_iov_len.saturating_add(len);
    }

    let mut data = [0u8; 4096];
    let read_cap = total_iov_len.min(data.len());
    let mut fds = [0u32; 8];
    let max_fds = if mh.msg_control != 0 && mh.msg_controllen >= 20 {
        (((mh.msg_controllen as usize) - size_of::<CMsgHdr64>()) / 4).min(fds.len())
    } else {
        0
    };

    let (got_bytes, got_fds) = match ops.unix_recvmsg(fd, &mut data[..read_cap], &mut fds[..max_fds], nonblock) {
        Ok(v) => v,
        Err(err) => return to_neg_errno(err),
    };

    let mut copied = 0usize;
    for &(base, len) in &iovs[..iov_count] {
        if copied >= got_bytes {
            break;
        }
        let step = len.min(got_bytes - copied);
        if step > 0 {
            if ops.copy_to_user(base, &data[copied..copied + step]).is_err() {
                return -EFAULT;
            }
            copied += step;
        }
    }

    let mut out_ctrl_len = 0u64;
    if mh.msg_control != 0 && got_fds > 0 {
        let cmsg_len = size_of::<CMsgHdr64>() + got_fds * 4;
        let ch = CMsgHdr64 {
            cmsg_len: cmsg_len as u64,
            cmsg_level: SOL_SOCKET,
            cmsg_type: SCM_RIGHTS,
        };
        let mut cbuf = [0u8; 64];
        // SAFETY: `cbuf` is large enough for header + up to 8 FDs (48 bytes).
        unsafe {
            core::ptr::write_unaligned(cbuf.as_mut_ptr() as *mut CMsgHdr64, ch);
        }
        for k in 0..got_fds {
            let pos = size_of::<CMsgHdr64>() + k * 4;
            cbuf[pos..pos + 4].copy_from_slice(&(fds[k] as i32).to_le_bytes());
        }
        let aligned = (cmsg_len + 7) & !7;
        if ops
            .copy_to_user(mh.msg_control, &cbuf[..aligned.min(mh.msg_controllen as usize)])
            .is_err()
        {
            return -EFAULT;
        }
        out_ctrl_len = aligned as u64;
    }
    let _ = ops.copy_to_user(msg_ptr.wrapping_add(40), &out_ctrl_len.to_le_bytes());
    copied as i64
}

fn sys_memfd_create(ops: &dyn SyscallHost, name_ptr: u64, flags: u64) -> i64 {
    let mut name_buf = [0u8; 64];
    let nlen = if name_ptr != 0 {
        match copy_user_cstr(ops, name_ptr, &mut name_buf) {
            Ok(n) => n,
            Err(e) => return e,
        }
    } else {
        0
    };
    let name = core::str::from_utf8(&name_buf[..nlen]).unwrap_or("memfd");
    let cloexec = (flags & 1 /* MFD_CLOEXEC */) != 0;
    match ops.memfd_create(name, cloexec) {
        Ok(fd) => i64::from(fd),
        Err(err) => to_neg_errno(err),
    }
}

fn sys_listen(ops: &dyn SyscallHost, fd_raw: u64, backlog_raw: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    let backlog = (backlog_raw as i32).max(1) as usize;
    match ops.socket_listen(fd, backlog) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_accept4(
    ops: &dyn SyscallHost,
    fd_raw: u64,
    addr_ptr: u64,
    addrlen_ptr: u64,
    flags: u64,
) -> i64 {
    if (flags & !(SOCK_CLOEXEC | SOCK_NONBLOCK)) != 0 {
        return -EINVAL;
    }
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    if addr_ptr != 0 && addrlen_ptr == 0 {
        return -EFAULT;
    }
    let mut caller_len = 0usize;
    if addr_ptr != 0 {
        let mut raw_len = [0u8; 4];
        if let Err(err) = ops.copy_from_user(&mut raw_len, addrlen_ptr) {
            return to_neg_errno(err);
        }
        let len_i32 = i32::from_le_bytes(raw_len);
        if len_i32 < 0 {
            return -EINVAL;
        }
        caller_len = len_i32 as usize;
    }

    let cloexec = (flags & SOCK_CLOEXEC) != 0;
    let nonblock = (flags & SOCK_NONBLOCK) != 0;
    let (new_fd, rip, rport) = match ops.socket_accept(fd, cloexec, nonblock) {
        Ok(v) => v,
        Err(err) => return to_neg_errno(err),
    };

    if addr_ptr != 0 {
        let mut sa = [0u8; SOCKADDR_IN_LEN];
        sa[0..2].copy_from_slice(&(AF_INET as u16).to_le_bytes());
        sa[2..4].copy_from_slice(&rport.to_be_bytes());
        sa[4..8].copy_from_slice(&rip);
        let copy_len = caller_len.min(SOCKADDR_IN_LEN);
        if copy_len > 0
            && let Err(err) = ops.copy_to_user(addr_ptr, &sa[..copy_len])
        {
            let _ = ops.close_handle(new_fd);
            return to_neg_errno(err);
        }
        if let Err(err) =
            ops.copy_to_user(addrlen_ptr, &(SOCKADDR_IN_LEN as u32).to_le_bytes())
        {
            let _ = ops.close_handle(new_fd);
            return to_neg_errno(err);
        }
    }
    i64::from(new_fd)
}

fn sys_sendto(
    ops: &dyn SyscallHost,
    fd_raw: u64,
    buf_ptr: u64,
    len_raw: u64,
    addr_ptr: u64,
    addr_len: u64,
) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    if addr_ptr == 0 {
        let len = (len_raw as usize).min(4096);
        let mut kbuf = [0u8; 4096];
        if len > 0 {
            if let Err(err) = ops.copy_from_user(&mut kbuf[..len], buf_ptr) {
                return to_neg_errno(err);
            }
        }
        match ops.unix_sendmsg(fd, &kbuf[..len], &[]) {
            Ok(n) => return n as i64,
            Err(HostError::InvalidArgument) => {
                return match ops.socket_send_to(fd, [0; 4], 0, &kbuf[..len.min(MAX_DGRAM)]) {
                    Ok(n) => n as i64,
                    Err(err) => to_neg_errno(err),
                };
            }
            Err(err) => return to_neg_errno(err),
        }
    }
    let len = len_raw as usize;
    if len > MAX_DGRAM {
        return -EINVAL;
    }
    let (ip, port) = match read_sockaddr_in(ops, addr_ptr, addr_len) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut kbuf = [0u8; MAX_DGRAM];
    if len > 0 {
        if let Err(err) = ops.copy_from_user(&mut kbuf[..len], buf_ptr) {
            return to_neg_errno(err);
        }
    }
    match ops.socket_send_to(fd, ip, port, &kbuf[..len]) {
        Ok(n) => n as i64,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_recvfrom(
    ops: &dyn SyscallHost,
    fd_raw: u64,
    buf_ptr: u64,
    len_raw: u64,
    flags: u64,
    addr_ptr: u64,
    addrlen_ptr: u64,
) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    if addr_ptr == 0 {
        let nonblock = (flags & 0x40 /* MSG_DONTWAIT */) != 0;
        let want = (len_raw as usize).min(4096);
        let mut kbuf = [0u8; 4096];
        match ops.unix_recvmsg(fd, &mut kbuf[..want], &mut [], nonblock) {
            Ok((n, _)) => {
                if n > 0 {
                    if let Err(err) = ops.copy_to_user(buf_ptr, &kbuf[..n]) {
                        return to_neg_errno(err);
                    }
                }
                return n as i64;
            }
            Err(HostError::InvalidArgument) => {
                let dgram_want = want.min(MAX_DGRAM);
                let (n, _ip, _port) = match ops.socket_recv_from(fd, &mut kbuf[..dgram_want]) {
                    Ok(v) => v,
                    Err(err) => return to_neg_errno(err),
                };
                if let Err(err) = ops.copy_to_user(buf_ptr, &kbuf[..n]) {
                    return to_neg_errno(err);
                }
                return n as i64;
            }
            Err(err) => return to_neg_errno(err),
        }
    }
    let want = (len_raw as usize).min(MAX_DGRAM);
    let mut kbuf = [0u8; MAX_DGRAM];
    let (n, ip, port) = match ops.socket_recv_from(fd, &mut kbuf[..want]) {
        Ok(v) => v,
        Err(err) => return to_neg_errno(err),
    };
    if let Err(err) = ops.copy_to_user(buf_ptr, &kbuf[..n]) {
        return to_neg_errno(err);
    }
    let mut sa = [0u8; SOCKADDR_IN_LEN];
    sa[0..2].copy_from_slice(&(AF_INET as u16).to_le_bytes());
    sa[2..4].copy_from_slice(&port.to_be_bytes());
    sa[4..8].copy_from_slice(&ip);
    if let Err(err) = ops.copy_to_user(addr_ptr, &sa) {
        return to_neg_errno(err);
    }
    if addrlen_ptr != 0 {
        if let Err(err) = ops.copy_to_user(addrlen_ptr, &(SOCKADDR_IN_LEN as u32).to_le_bytes()) {
            return to_neg_errno(err);
        }
    }
    n as i64
}

fn write_sockaddr_in(
    ops: &dyn SyscallHost,
    addr_ptr: u64,
    addrlen_ptr: u64,
    ip: [u8; 4],
    port: u16,
) -> i64 {
    if addr_ptr == 0 {
        return -EINVAL;
    }
    if addrlen_ptr != 0 {
        let mut raw_len = [0u8; 4];
        if let Err(err) = ops.copy_from_user(&mut raw_len, addrlen_ptr) {
            return to_neg_errno(err);
        }
        if u32::from_le_bytes(raw_len) < SOCKADDR_IN_LEN as u32 {
            return -EINVAL;
        }
    }
    let mut sa = [0u8; SOCKADDR_IN_LEN];
    sa[0..2].copy_from_slice(&(AF_INET as u16).to_le_bytes());
    sa[2..4].copy_from_slice(&port.to_be_bytes());
    sa[4..8].copy_from_slice(&ip);
    if let Err(err) = ops.copy_to_user(addr_ptr, &sa) {
        return to_neg_errno(err);
    }
    if addrlen_ptr != 0 {
        if let Err(err) = ops.copy_to_user(addrlen_ptr, &(SOCKADDR_IN_LEN as u32).to_le_bytes()) {
            return to_neg_errno(err);
        }
    }
    0
}

fn sys_getsockname(
    ops: &dyn SyscallHost,
    fd_raw: u64,
    addr_ptr: u64,
    addrlen_ptr: u64,
) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    let (ip, port) = match ops.socket_local_addr(fd) {
        Ok(v) => v,
        Err(err) => return to_neg_errno(err),
    };
    write_sockaddr_in(ops, addr_ptr, addrlen_ptr, ip, port)
}

fn sys_getpeername(
    ops: &dyn SyscallHost,
    fd_raw: u64,
    addr_ptr: u64,
    addrlen_ptr: u64,
) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    let (ip, port) = match ops.socket_peer_addr(fd) {
        Ok(v) => v,
        Err(err) => return to_neg_errno(err),
    };
    write_sockaddr_in(ops, addr_ptr, addrlen_ptr, ip, port)
}

fn sys_shutdown(ops: &dyn SyscallHost, fd_raw: u64, how: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    let how = match how {
        SHUT_RD => 0,
        SHUT_WR => 1,
        SHUT_RDWR => 2,
        _ => return -EINVAL,
    };
    match ops.socket_shutdown(fd, how) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_drm_ioctl(ops: &dyn SyscallHost, req: u64, arg_ptr: u64) -> i64 {
    const DRM_IOCTL_VERSION: u64 = 0xc040_6400;
    const DRM_IOCTL_GET_CAP: u64 = 0xc010_640c;
    const DRM_IOCTL_MODE_GETRESOURCES: u64 = 0xc040_64a0;
    const DRM_IOCTL_MODE_GETCRTC: u64 = 0xc068_64a1;
    const DRM_IOCTL_MODE_SETCRTC: u64 = 0xc068_64a2;
    const DRM_IOCTL_MODE_GETENCODER: u64 = 0xc014_64a6;
    const DRM_IOCTL_MODE_GETCONNECTOR: u64 = 0xc050_64a7;
    const DRM_IOCTL_MODE_ADDFB: u64 = 0xc01c_64ae;
    const DRM_IOCTL_MODE_ADDFB2: u64 = 0xc068_64b8;
    const DRM_IOCTL_MODE_PAGE_FLIP: u64 = 0xc018_64b0;
    const DRM_IOCTL_MODE_CREATE_DUMB: u64 = 0xc020_64b2;
    const DRM_IOCTL_MODE_MAP_DUMB: u64 = 0xc010_64b3;
    const DRM_IOCTL_MODE_DESTROY_DUMB: u64 = 0xc004_64b4;
    const DRM_CAP_DUMB_BUFFER: u64 = 1;

    let Some((w, h)) = ops.display_info() else {
        return -ENOTTY;
    };

    match req {
        DRM_IOCTL_VERSION => {
            let mut raw = [0u8; 64];
            if let Err(err) = ops.copy_from_user(&mut raw, arg_ptr) {
                return to_neg_errno(err);
            }
            raw[0..4].copy_from_slice(&1u32.to_le_bytes()); // version_major
            raw[4..8].copy_from_slice(&0u32.to_le_bytes()); // version_minor
            raw[8..12].copy_from_slice(&0u32.to_le_bytes()); // version_patchlevel
            let name = b"roket_drm";
            let name_len = u64::from_le_bytes([
                raw[16], raw[17], raw[18], raw[19], raw[20], raw[21], raw[22], raw[23],
            ]);
            let name_ptr = u64::from_le_bytes([
                raw[24], raw[25], raw[26], raw[27], raw[28], raw[29], raw[30], raw[31],
            ]);
            if name_ptr != 0 && name_len > 0 {
                let n = (name_len as usize).min(name.len());
                let _ = ops.copy_to_user(name_ptr, &name[..n]);
            }
            raw[16..24].copy_from_slice(&(name.len() as u64).to_le_bytes());
            match ops.copy_to_user(arg_ptr, &raw) {
                Ok(()) => 0,
                Err(err) => to_neg_errno(err),
            }
        }
        DRM_IOCTL_GET_CAP => {
            let mut raw = [0u8; 16];
            if let Err(err) = ops.copy_from_user(&mut raw, arg_ptr) {
                return to_neg_errno(err);
            }
            let cap = u64::from_le_bytes([
                raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
            ]);
            let val = if cap == DRM_CAP_DUMB_BUFFER { 1u64 } else { 0u64 };
            raw[8..16].copy_from_slice(&val.to_le_bytes());
            match ops.copy_to_user(arg_ptr, &raw) {
                Ok(()) => 0,
                Err(err) => to_neg_errno(err),
            }
        }
        DRM_IOCTL_MODE_GETRESOURCES => {
            let mut raw = [0u8; 64];
            if let Err(err) = ops.copy_from_user(&mut raw, arg_ptr) {
                return to_neg_errno(err);
            }
            let crtc_ptr = u64::from_le_bytes([
                raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15],
            ]);
            let conn_ptr = u64::from_le_bytes([
                raw[16], raw[17], raw[18], raw[19], raw[20], raw[21], raw[22], raw[23],
            ]);
            let enc_ptr = u64::from_le_bytes([
                raw[24], raw[25], raw[26], raw[27], raw[28], raw[29], raw[30], raw[31],
            ]);
            let count_crtcs = u32::from_le_bytes([raw[36], raw[37], raw[38], raw[39]]);
            let count_conns = u32::from_le_bytes([raw[40], raw[41], raw[42], raw[43]]);
            let count_encs = u32::from_le_bytes([raw[44], raw[45], raw[46], raw[47]]);
            if crtc_ptr != 0 && count_crtcs >= 1 {
                let _ = ops.copy_to_user(crtc_ptr, &1u32.to_le_bytes());
            }
            if enc_ptr != 0 && count_encs >= 1 {
                let _ = ops.copy_to_user(enc_ptr, &2u32.to_le_bytes());
            }
            if conn_ptr != 0 && count_conns >= 1 {
                let _ = ops.copy_to_user(conn_ptr, &3u32.to_le_bytes());
            }
            raw[32..36].copy_from_slice(&0u32.to_le_bytes()); // count_fbs
            raw[36..40].copy_from_slice(&1u32.to_le_bytes()); // count_crtcs
            raw[40..44].copy_from_slice(&1u32.to_le_bytes()); // count_connectors
            raw[44..48].copy_from_slice(&1u32.to_le_bytes()); // count_encoders
            raw[48..52].copy_from_slice(&1u32.to_le_bytes()); // min_width
            raw[52..56].copy_from_slice(&4096u32.to_le_bytes()); // max_width
            raw[56..60].copy_from_slice(&1u32.to_le_bytes()); // min_height
            raw[60..64].copy_from_slice(&4096u32.to_le_bytes()); // max_height
            match ops.copy_to_user(arg_ptr, &raw) {
                Ok(()) => 0,
                Err(err) => to_neg_errno(err),
            }
        }
        DRM_IOCTL_MODE_GETENCODER => {
            let mut raw = [0u8; 20];
            raw[0..4].copy_from_slice(&2u32.to_le_bytes()); // encoder_id
            raw[4..8].copy_from_slice(&0u32.to_le_bytes()); // DRM_MODE_ENCODER_NONE
            raw[8..12].copy_from_slice(&1u32.to_le_bytes()); // crtc_id
            raw[12..16].copy_from_slice(&1u32.to_le_bytes()); // possible_crtcs
            raw[16..20].copy_from_slice(&0u32.to_le_bytes()); // possible_clones
            match ops.copy_to_user(arg_ptr, &raw) {
                Ok(()) => 0,
                Err(err) => to_neg_errno(err),
            }
        }
        DRM_IOCTL_MODE_GETCONNECTOR => {
            let mut raw = [0u8; 80];
            if let Err(err) = ops.copy_from_user(&mut raw, arg_ptr) {
                return to_neg_errno(err);
            }
            let encs_ptr = u64::from_le_bytes([
                raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
            ]);
            let modes_ptr = u64::from_le_bytes([
                raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15],
            ]);
            let count_modes = u32::from_le_bytes([raw[32], raw[33], raw[34], raw[35]]);
            let count_encs = u32::from_le_bytes([raw[40], raw[41], raw[42], raw[43]]);
            if encs_ptr != 0 && count_encs >= 1 {
                let _ = ops.copy_to_user(encs_ptr, &2u32.to_le_bytes());
            }
            if modes_ptr != 0 && count_modes >= 1 {
                let mut mode = [0u8; 68];
                let clock = w.saturating_mul(h).saturating_mul(60) / 1000;
                mode[0..4].copy_from_slice(&clock.to_le_bytes());
                mode[4..6].copy_from_slice(&(w as u16).to_le_bytes()); // hdisplay
                mode[12..14].copy_from_slice(&(h as u16).to_le_bytes()); // vdisplay
                mode[28..32].copy_from_slice(&60u32.to_le_bytes()); // vrefresh
                let _ = ops.copy_to_user(modes_ptr, &mode);
            }
            raw[32..36].copy_from_slice(&1u32.to_le_bytes()); // count_modes
            raw[36..40].copy_from_slice(&0u32.to_le_bytes()); // count_props
            raw[40..44].copy_from_slice(&1u32.to_le_bytes()); // count_encoders
            raw[44..48].copy_from_slice(&2u32.to_le_bytes()); // encoder_id
            raw[48..52].copy_from_slice(&3u32.to_le_bytes()); // connector_id
            raw[52..56].copy_from_slice(&15u32.to_le_bytes()); // DRM_MODE_CONNECTOR_VIRTUAL
            raw[56..60].copy_from_slice(&1u32.to_le_bytes()); // connector_type_id
            raw[60..64].copy_from_slice(&1u32.to_le_bytes()); // DRM_MODE_CONNECTED
            match ops.copy_to_user(arg_ptr, &raw) {
                Ok(()) => 0,
                Err(err) => to_neg_errno(err),
            }
        }
        DRM_IOCTL_MODE_GETCRTC => {
            let mut raw = [0u8; 104];
            raw[8..12].copy_from_slice(&1u32.to_le_bytes()); // crtc_id
            raw[12..16].copy_from_slice(&ops.drm_active_fb().to_le_bytes());
            raw[28..32].copy_from_slice(&1u32.to_le_bytes()); // mode_valid
            raw[36..38].copy_from_slice(&(w as u16).to_le_bytes());
            raw[44..46].copy_from_slice(&(h as u16).to_le_bytes());
            raw[60..64].copy_from_slice(&60u32.to_le_bytes());
            match ops.copy_to_user(arg_ptr, &raw) {
                Ok(()) => 0,
                Err(err) => to_neg_errno(err),
            }
        }
        DRM_IOCTL_MODE_SETCRTC => {
            let mut raw = [0u8; 104];
            if let Err(err) = ops.copy_from_user(&mut raw, arg_ptr) {
                return to_neg_errno(err);
            }
            let fb_id = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
            match ops.drm_present_fb(fb_id) {
                Ok(()) => 0,
                Err(err) => to_neg_errno(err),
            }
        }
        DRM_IOCTL_MODE_PAGE_FLIP => {
            let mut raw = [0u8; 24];
            if let Err(err) = ops.copy_from_user(&mut raw, arg_ptr) {
                return to_neg_errno(err);
            }
            let fb_id = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
            match ops.drm_present_fb(fb_id) {
                Ok(()) => 0,
                Err(err) => to_neg_errno(err),
            }
        }
        DRM_IOCTL_MODE_CREATE_DUMB => {
            let mut raw = [0u8; 32];
            if let Err(err) = ops.copy_from_user(&mut raw, arg_ptr) {
                return to_neg_errno(err);
            }
            let bh = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
            let bw = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
            let bpp = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
            match ops.drm_create_dumb(bw, bh, bpp) {
                Ok((handle, pitch, size)) => {
                    raw[16..20].copy_from_slice(&handle.to_le_bytes());
                    raw[20..24].copy_from_slice(&pitch.to_le_bytes());
                    raw[24..32].copy_from_slice(&size.to_le_bytes());
                    match ops.copy_to_user(arg_ptr, &raw) {
                        Ok(()) => 0,
                        Err(err) => to_neg_errno(err),
                    }
                }
                Err(err) => to_neg_errno(err),
            }
        }
        DRM_IOCTL_MODE_MAP_DUMB => {
            let mut raw = [0u8; 16];
            if let Err(err) = ops.copy_from_user(&mut raw, arg_ptr) {
                return to_neg_errno(err);
            }
            let handle = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
            match ops.drm_map_dumb(handle) {
                Ok(off) => {
                    raw[8..16].copy_from_slice(&off.to_le_bytes());
                    match ops.copy_to_user(arg_ptr, &raw) {
                        Ok(()) => 0,
                        Err(err) => to_neg_errno(err),
                    }
                }
                Err(err) => to_neg_errno(err),
            }
        }
        DRM_IOCTL_MODE_DESTROY_DUMB => {
            let mut raw = [0u8; 4];
            if let Err(err) = ops.copy_from_user(&mut raw, arg_ptr) {
                return to_neg_errno(err);
            }
            let handle = u32::from_le_bytes(raw);
            match ops.drm_destroy_dumb(handle) {
                Ok(()) => 0,
                Err(err) => to_neg_errno(err),
            }
        }
        DRM_IOCTL_MODE_ADDFB => {
            let mut raw = [0u8; 28];
            if let Err(err) = ops.copy_from_user(&mut raw, arg_ptr) {
                return to_neg_errno(err);
            }
            let bw = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
            let bh = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
            let pitch = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
            let handle = u32::from_le_bytes([raw[24], raw[25], raw[26], raw[27]]);
            match ops.drm_add_fb(handle, bw, bh, pitch) {
                Ok(fb_id) => {
                    raw[0..4].copy_from_slice(&fb_id.to_le_bytes());
                    match ops.copy_to_user(arg_ptr, &raw) {
                        Ok(()) => 0,
                        Err(err) => to_neg_errno(err),
                    }
                }
                Err(err) => to_neg_errno(err),
            }
        }
        DRM_IOCTL_MODE_ADDFB2 => {
            let mut raw = [0u8; 104];
            if let Err(err) = ops.copy_from_user(&mut raw, arg_ptr) {
                return to_neg_errno(err);
            }
            let bw = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
            let bh = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
            let handle = u32::from_le_bytes([raw[20], raw[21], raw[22], raw[23]]);
            let pitch = u32::from_le_bytes([raw[36], raw[37], raw[38], raw[39]]);
            match ops.drm_add_fb(handle, bw, bh, pitch) {
                Ok(fb_id) => {
                    raw[0..4].copy_from_slice(&fb_id.to_le_bytes());
                    match ops.copy_to_user(arg_ptr, &raw) {
                        Ok(()) => 0,
                        Err(err) => to_neg_errno(err),
                    }
                }
                Err(err) => to_neg_errno(err),
            }
        }
        _ => -ENOTTY,
    }
}

fn try_evdev_ioctl(ops: &dyn SyscallHost, fd: u32, req: u64, arg_ptr: u64) -> Option<i64> {
    let mut name_buf = [0u8; 64];
    let (name_len, is_kbd) = ops.input_device_info(fd, &mut name_buf)?;
    let dir = (req >> 30) & 0x3;
    let size = ((req >> 16) & 0x3FFF) as usize;
    let typ = (req >> 8) & 0xFF;
    let nr = req & 0xFF;
    if typ != b'E' as u64 {
        return None;
    }
    match (dir, nr) {
        (2, 0x01) => {
            // EVIOCGVERSION
            let ver: u32 = 0x0001_0001;
            Some(match ops.copy_to_user(arg_ptr, &ver.to_le_bytes()) {
                Ok(()) => 0,
                Err(err) => to_neg_errno(err),
            })
        }
        (2, 0x02) => {
            // EVIOCGID (struct input_id: bustype, vendor, product, version)
            let mut id = [0u8; 8];
            id[0..2].copy_from_slice(&0x06u16.to_le_bytes()); // BUS_VIRTUAL
            id[2..4].copy_from_slice(&0x1AF4u16.to_le_bytes()); // VirtIO
            id[4..6].copy_from_slice(&(if is_kbd { 1u16 } else { 2u16 }).to_le_bytes());
            id[6..8].copy_from_slice(&1u16.to_le_bytes());
            Some(match ops.copy_to_user(arg_ptr, &id) {
                Ok(()) => 0,
                Err(err) => to_neg_errno(err),
            })
        }
        (2, 0x06) => {
            // EVIOCGNAME(len)
            let cap = size.min(name_buf.len());
            let mut out = [0u8; 64];
            let n = name_len.min(cap.saturating_sub(1));
            out[..n].copy_from_slice(&name_buf[..n]);
            Some(match ops.copy_to_user(arg_ptr, &out[..cap]) {
                Ok(()) => (n + 1).min(cap) as i64,
                Err(err) => to_neg_errno(err),
            })
        }
        (2, 0x20..=0x3F) => {
            // EVIOCGBIT(ev, len)
            let ev = nr - 0x20;
            let mut bits = [0u8; 32];
            if ev == 0 {
                // EV_SYN (0), EV_KEY (1), EV_REL (2 for pointer)
                bits[0] = if is_kbd { 0x03 } else { 0x07 };
            }
            let n = size.min(bits.len());
            Some(match ops.copy_to_user(arg_ptr, &bits[..n]) {
                Ok(()) => n as i64,
                Err(err) => to_neg_errno(err),
            })
        }
        (1, 0x90) => Some(0), // EVIOCGRAB
        _ => Some(-ENOTTY),
    }
}

fn sys_ioctl(ops: &dyn SyscallHost, fd_raw: u64, req: u64, arg_ptr: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    if ops.stat_handle(fd).is_err() {
        return -EBADF;
    }
    if ops.drm_is_card(fd) {
        return sys_drm_ioctl(ops, req, arg_ptr);
    }
    if let Some(rc) = try_evdev_ioctl(ops, fd, req, arg_ptr) {
        return rc;
    }
    if req == FBIOGET_VSCREENINFO {
        let Some((w, h)) = ops.display_info() else {
            return -ENOTTY;
        };
        let mut vinfo = [0u8; 160];
        vinfo[0..4].copy_from_slice(&w.to_le_bytes()); // xres
        vinfo[4..8].copy_from_slice(&h.to_le_bytes()); // yres
        vinfo[8..12].copy_from_slice(&w.to_le_bytes()); // xres_virtual
        vinfo[12..16].copy_from_slice(&h.to_le_bytes()); // yres_virtual
        vinfo[24..28].copy_from_slice(&32u32.to_le_bytes()); // bits_per_pixel
        // Truecolor BGRX bitfields: red@16(8), green@8(8), blue@0(8)
        vinfo[40..44].copy_from_slice(&16u32.to_le_bytes());
        vinfo[44..48].copy_from_slice(&8u32.to_le_bytes());
        vinfo[52..56].copy_from_slice(&8u32.to_le_bytes());
        vinfo[56..60].copy_from_slice(&8u32.to_le_bytes());
        vinfo[64..68].copy_from_slice(&0u32.to_le_bytes());
        vinfo[68..72].copy_from_slice(&8u32.to_le_bytes());
        return match ops.copy_to_user(arg_ptr, &vinfo) {
            Ok(()) => 0,
            Err(err) => to_neg_errno(err),
        };
    }
    if req == FBIOGET_FSCREENINFO {
        let Some((w, h)) = ops.display_info() else {
            return -ENOTTY;
        };
        let mut id = [0u8; 16];
        id[..11].copy_from_slice(b"virtio_gpu\0");
        let finfo = FbFixScreenInfo {
            id,
            smem_start: 0,
            smem_len: w.saturating_mul(h).saturating_mul(4),
            type_: FB_TYPE_PACKED_PIXELS,
            type_aux: 0,
            visual: FB_VISUAL_TRUECOLOR,
            xpanstep: 0,
            ypanstep: 0,
            ywrapstep: 0,
            _pad0: 0,
            line_length: w.saturating_mul(4),
            _pad1: 0,
            mmio_start: 0,
            mmio_len: 0,
            accel: 0,
            capabilities: 0,
            reserved: [0; 2],
            _pad2: 0,
        };
        // SAFETY: `FbFixScreenInfo` is `#[repr(C)]` POD of 80 initialized bytes with zero uninit padding.
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (&finfo as *const FbFixScreenInfo).cast::<u8>(),
                size_of::<FbFixScreenInfo>(),
            )
        };
        return match ops.copy_to_user(arg_ptr, bytes) {
            Ok(()) => 0,
            Err(err) => to_neg_errno(err),
        };
    }
    if req == FBIOPAN_DISPLAY || req == FBIO_WAITFORVSYNC {
        if ops.display_info().is_none() {
            return -ENOTTY;
        }
        return match ops.flush_display() {
            Ok(()) => 0,
            Err(err) => to_neg_errno(err),
        };
    }
    if matches!(
        req,
        TCGETS | TCSETS | TCSETSW | TCSETSF | TIOCGWINSZ | TIOCSWINSZ | TIOCGPTN | TIOCSPTLCK
    ) {
        if arg_ptr == 0 {
            return -EFAULT;
        }
    }
    match req {
        TCGETS => match ops.console_get_mode(fd) {
            Ok((raw, echo)) => {
                let mut iflag: u32 = 0x0100 | 0x0400; // ICRNL | IXON
                let mut lflag: u32 = 0;
                if !raw {
                    lflag |= TC_ICANON | TC_ECHO;
                    iflag |= 0x0001; // BRKINT
                } else if echo {
                    lflag |= TC_ECHO;
                }
                let mut t = KernelTermios {
                    c_iflag: iflag,
                    c_oflag: 0x1,  // OPOST
                    c_cflag: 0x30, // CS8
                    c_lflag: lflag,
                    c_line: 0,
                    c_cc: [0; 19],
                };
                t.c_cc[TC_VMIN] = 1;
                t.c_cc[TC_VTIME] = 0;
                // SAFETY: `KernelTermios` is `#[repr(C)]` (36 bytes) with no uninitialized padding.
                let bytes = unsafe {
                    core::slice::from_raw_parts(
                        (&t as *const KernelTermios) as *const u8,
                        size_of::<KernelTermios>(),
                    )
                };
                match ops.copy_to_user(arg_ptr, bytes) {
                    Ok(()) => 0,
                    Err(err) => to_neg_errno(err),
                }
            }
            Err(HostError::NotSupported) => -ENOTTY,
            Err(err) => to_neg_errno(err),
        },
        TCSETS | TCSETSW | TCSETSF => {
            let mut raw_bytes = [0u8; size_of::<KernelTermios>()];
            if let Err(err) = ops.copy_from_user(&mut raw_bytes, arg_ptr) {
                return to_neg_errno(err);
            }
            let lflag = u32::from_le_bytes([
                raw_bytes[12],
                raw_bytes[13],
                raw_bytes[14],
                raw_bytes[15],
            ]);
            let echo = (lflag & TC_ECHO) != 0;
            let raw = (lflag & TC_ICANON) == 0;
            match ops.console_set_mode(fd, raw, echo) {
                Ok(()) => 0,
                Err(HostError::NotSupported) => -ENOTTY,
                Err(err) => to_neg_errno(err),
            }
        }
        TIOCGWINSZ => match ops.console_size(fd) {
            Ok((cols, rows)) => {
                let ws = WinSize {
                    ws_row: rows,
                    ws_col: cols,
                    ws_xpixel: 0,
                    ws_ypixel: 0,
                };
                // SAFETY: `WinSize` is `#[repr(C)]` (8 bytes) with no uninitialized padding.
                let bytes = unsafe {
                    core::slice::from_raw_parts(
                        (&ws as *const WinSize) as *const u8,
                        size_of::<WinSize>(),
                    )
                };
                match ops.copy_to_user(arg_ptr, bytes) {
                    Ok(()) => 0,
                    Err(err) => to_neg_errno(err),
                }
            }
            Err(HostError::NotSupported) => -ENOTTY,
            Err(err) => to_neg_errno(err),
        },
        TIOCSWINSZ => {
            let mut raw = [0u8; size_of::<WinSize>()];
            if let Err(err) = ops.copy_from_user(&mut raw, arg_ptr) {
                return to_neg_errno(err);
            }
            let rows = u16::from_le_bytes([raw[0], raw[1]]);
            let cols = u16::from_le_bytes([raw[2], raw[3]]);
            match ops.set_console_size(fd, cols, rows) {
                Ok(()) => 0,
                Err(HostError::NotSupported) => match ops.console_size(fd) {
                    Ok(_) => 0,
                    Err(HostError::NotSupported) => -ENOTTY,
                    Err(err) => to_neg_errno(err),
                },
                Err(err) => to_neg_errno(err),
            }
        }
        TIOCGPTN => match ops.pty_number(fd) {
            Ok(id) => match ops.copy_to_user(arg_ptr, &id.to_le_bytes()) {
                Ok(()) => 0,
                Err(err) => to_neg_errno(err),
            },
            Err(HostError::NotSupported) => -ENOTTY,
            Err(err) => to_neg_errno(err),
        },
        TIOCSPTLCK => {
            let mut raw = [0u8; 4];
            if let Err(err) = ops.copy_from_user(&mut raw, arg_ptr) {
                return to_neg_errno(err);
            }
            let val = i32::from_le_bytes(raw);
            match ops.pty_set_locked(fd, val != 0) {
                Ok(()) => 0,
                Err(HostError::NotSupported) => -ENOTTY,
                Err(err) => to_neg_errno(err),
            }
        }
        _ => -ENOTTY,
    }
}

fn sys_newfstatat(
    ops: &dyn SyscallHost,
    dirfd_raw: u64,
    path_ptr: u64,
    stat_ptr: u64,
    flags: u64,
) -> i64 {
    let mut path_buf = [0u8; MAX_PATH_LEN];
    let len = match copy_user_cstr(ops, path_ptr, &mut path_buf) {
        Ok(n) => n,
        Err(e) => return e,
    };
    if len == 0 && (flags & AT_EMPTY_PATH) != 0 {
        return sys_fstat(ops, dirfd_raw, stat_ptr);
    }
    let Ok(path) = core::str::from_utf8(&path_buf[..len]) else {
        return -EINVAL;
    };
    let dirfd = dirfd_raw as i32;
    if !path.starts_with('/') && dirfd != AT_FDCWD {
        return -EBADF;
    }
    let fd = match ops.open_file(
        path,
        OpenFlags {
            read: true,
            write: false,
            create: false,
            truncate: false,
            directory: false,
            cloexec: false,
            nonblock: false,
            append: false,
        },
    ) {
        Ok(f) => f,
        Err(err) => return to_neg_errno(err),
    };
    let res = sys_fstat(ops, u64::from(fd), stat_ptr);
    let _ = ops.close_handle(fd);
    res
}

fn sys_gettimeofday(ops: &dyn SyscallHost, tv_ptr: u64, tz_ptr: u64) -> i64 {
    if tv_ptr != 0 {
        let ns = ops.monotonic_ns();
        let tv = Timeval64 {
            tv_sec: (ns / 1_000_000_000) as i64,
            tv_usec: ((ns % 1_000_000_000) / 1000) as i64,
        };
        // SAFETY: `Timeval64` is `#[repr(C)]` (16 bytes) with all fields initialized.
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (&tv as *const Timeval64) as *const u8,
                size_of::<Timeval64>(),
            )
        };
        if let Err(err) = ops.copy_to_user(tv_ptr, bytes) {
            return to_neg_errno(err);
        }
    }
    if tz_ptr != 0 {
        let raw = [0u8; 8];
        if let Err(err) = ops.copy_to_user(tz_ptr, &raw) {
            return to_neg_errno(err);
        }
    }
    0
}

fn sys_sysinfo(ops: &dyn SyscallHost, info_ptr: u64) -> i64 {
    if info_ptr == 0 {
        return -EFAULT;
    }
    let info = Sysinfo64 {
        uptime: (ops.monotonic_ns() / 1_000_000_000) as i64,
        loads: [0; 3],
        totalram: 256 * 1024 * 1024,
        freeram: 128 * 1024 * 1024,
        sharedram: 0,
        bufferram: 0,
        totalswap: 0,
        freeswap: 0,
        procs: 1,
        pad: 0,
        _align_high: 0,
        totalhigh: 0,
        freehigh: 0,
        mem_unit: 1,
        _f: [0; 4],
    };
    // SAFETY: `Sysinfo64` is `#[repr(C)]` (112 bytes) with all fields and padding initialized.
    let bytes = unsafe {
        core::slice::from_raw_parts(
            (&info as *const Sysinfo64) as *const u8,
            size_of::<Sysinfo64>(),
        )
    };
    match ops.copy_to_user(info_ptr, bytes) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_sigaltstack(ops: &dyn SyscallHost, ss_ptr: u64, oss_ptr: u64) -> i64 {
    const SS_ONSTACK: i32 = 1;
    const SS_DISABLE: i32 = 2;
    const SS_AUTODISARM: i32 = 1i32 << 31;
    const MINSIGSTKSZ: u64 = 2048;

    let (cur_sp, cur_flags, cur_size) = ops.get_alt_stack();
    if oss_ptr != 0 {
        let mut report_flags = cur_flags;
        if let Some(ctx) = ops.caller_signal_context()
            && (cur_flags & SS_DISABLE) == 0
            && cur_sp != 0
            && ctx.rsp >= cur_sp
            && ctx.rsp < cur_sp.saturating_add(cur_size)
        {
            report_flags |= SS_ONSTACK;
        }
        let oss = StackT64 {
            ss_sp: cur_sp,
            ss_flags: report_flags,
            _pad: 0,
            ss_size: cur_size,
        };
        // SAFETY: `StackT64` is `#[repr(C)]` (24 bytes) with all fields and padding initialized.
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (&oss as *const StackT64) as *const u8,
                size_of::<StackT64>(),
            )
        };
        if let Err(err) = ops.copy_to_user(oss_ptr, bytes) {
            return to_neg_errno(err);
        }
    }
    if ss_ptr != 0 {
        let mut raw = [0u8; size_of::<StackT64>()];
        if let Err(err) = ops.copy_from_user(&mut raw, ss_ptr) {
            return to_neg_errno(err);
        }
        let sp = u64::from_le_bytes([
            raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
        ]);
        let flags = i32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
        let size = u64::from_le_bytes([
            raw[16], raw[17], raw[18], raw[19], raw[20], raw[21], raw[22], raw[23],
        ]);
        if (flags & !(SS_DISABLE | SS_AUTODISARM)) != 0 {
            return -EINVAL;
        }
        if (flags & SS_DISABLE) != 0 {
            ops.set_alt_stack(0, SS_DISABLE, 0);
        } else {
            if size < MINSIGSTKSZ || sp == 0 {
                return -ENOMEM;
            }
            ops.set_alt_stack(sp, flags & SS_AUTODISARM, size);
        }
    }
    0
}

fn sys_tkill(ops: &dyn SyscallHost, tid_raw: u64, sig_raw: u64) -> i64 {
    let tid = tid_raw as i64;
    if tid <= 0 || sig_raw > 64 {
        return -EINVAL;
    }
    let cur_pid = ops.current_pid();
    if ops.has_thread_in_process(cur_pid, tid as u64) {
        if sig_raw == 0 {
            return 0;
        }
        return sys_kill(ops, cur_pid, sig_raw);
    }
    sys_kill(ops, tid as u64, sig_raw)
}

fn sys_tgkill(ops: &dyn SyscallHost, tgid_raw: u64, tid_raw: u64, sig_raw: u64) -> i64 {
    let tgid = tgid_raw as i64;
    let tid = tid_raw as i64;
    if tgid <= 0 || tid <= 0 || sig_raw > 64 {
        return -EINVAL;
    }
    if !ops.has_thread_in_process(tgid as u64, tid as u64) {
        return -ESRCH;
    }
    if sig_raw == 0 {
        return 0;
    }
    sys_kill(ops, tgid as u64, sig_raw)
}

fn sys_readlink(ops: &dyn SyscallHost, path_ptr: u64, buf_ptr: u64, bufsize_raw: u64) -> i64 {
    sys_readlinkat(ops, AT_FDCWD as i64 as u64, path_ptr, buf_ptr, bufsize_raw)
}

fn sys_readlinkat(
    ops: &dyn SyscallHost,
    dirfd_raw: u64,
    path_ptr: u64,
    buf_ptr: u64,
    bufsize_raw: u64,
) -> i64 {
    if buf_ptr == 0 {
        return -EFAULT;
    }
    let Ok(bufsize) = usize::try_from(bufsize_raw) else {
        return -EINVAL;
    };
    if bufsize == 0 {
        return -EINVAL;
    }
    let mut pbuf = [0u8; MAX_PATH_LEN];
    let plen = match copy_user_cstr(ops, path_ptr, &mut pbuf) {
        Ok(n) if n > 0 => n,
        Ok(_) => return -ENOENT,
        Err(e) => return e,
    };
    let Ok(path) = core::str::from_utf8(&pbuf[..plen]) else {
        return -EINVAL;
    };
    if !path.starts_with('/') && (dirfd_raw as i32) != AT_FDCWD {
        return -EBADF;
    }
    let mut target = [0u8; MAX_PATH_LEN];
    match ops.read_link(path, &mut target) {
        Ok(n) => {
            let copy_len = n.min(bufsize);
            if let Err(e) = ops.copy_to_user(buf_ptr, &target[..copy_len]) {
                return to_neg_errno(e);
            }
            copy_len as i64
        }
        Err(err) => to_neg_errno(err),
    }
}

fn sys_prctl(ops: &dyn SyscallHost, option: u64, arg2: u64) -> i64 {
    const PR_SET_NAME: u64 = 15;
    const PR_GET_NAME: u64 = 16;
    match option {
        PR_SET_NAME => {
            let mut name_buf = [0u8; 16];
            let _ = copy_user_cstr(ops, arg2, &mut name_buf);
            0
        }
        PR_GET_NAME => {
            if arg2 == 0 {
                return -EFAULT;
            }
            let name = b"roket-thread\0\0\0\0";
            match ops.copy_to_user(arg2, name) {
                Ok(()) => 0,
                Err(e) => to_neg_errno(e),
            }
        }
        _ => 0,
    }
}

fn sys_sched_getaffinity(ops: &dyn SyscallHost, pid_raw: u64, size_raw: u64, mask_ptr: u64) -> i64 {
    let pid = pid_raw as i64;
    if pid < 0 || size_raw < 8 {
        return -EINVAL;
    }
    if mask_ptr == 0 {
        return -EFAULT;
    }
    let mut mask = [0u8; 8];
    mask[0] = 1; // CPU 0 online
    match ops.copy_to_user(mask_ptr, &mask) {
        Ok(()) => 8,
        Err(e) => to_neg_errno(e),
    }
}

fn sys_fsync(ops: &dyn SyscallHost, fd_raw: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    // VirtIO-blk writes are already synchronous; nothing to flush.
    match ops.stat_handle(fd) {
        Ok(_) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_set_robust_list(len: u64) -> i64 {
    if len != 24 {
        return -EINVAL;
    }
    0
}

fn sys_prlimit64(ops: &dyn SyscallHost, resource: u64, old_limit_ptr: u64) -> i64 {
    if old_limit_ptr != 0 {
        // RLIMIT_NOFILE (7) => 256, others => 8 MiB / 64 MiB
        let (cur, max): (u64, u64) = if resource == 7 {
            (256, 256)
        } else {
            (8 * 1024 * 1024, 64 * 1024 * 1024)
        };
        let mut raw = [0u8; 16];
        raw[0..8].copy_from_slice(&cur.to_le_bytes());
        raw[8..16].copy_from_slice(&max.to_le_bytes());
        if let Err(err) = ops.copy_to_user(old_limit_ptr, &raw) {
            return to_neg_errno(err);
        }
    }
    0
}

fn sys_getdents64(ops: &dyn SyscallHost, fd_raw: u64, dirp: u64, count_raw: u64) -> i64 {
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    let Ok(count) = usize::try_from(count_raw) else {
        return -EINVAL;
    };
    if count < 24 || dirp == 0 {
        return -EINVAL;
    }

    let mut written = 0usize;
    let mut name_buf = [0u8; 256];
    let mut idx: u64 = 1;

    while written + 24 <= count {
        let entry = match ops.next_dir_entry(fd, &mut name_buf) {
            Ok(Some(e)) => e,
            Ok(None) => break,
            Err(err) => {
                return if written > 0 {
                    written as i64
                } else {
                    to_neg_errno(err)
                };
            }
        };
        let (name_len, is_dir) = entry;
        let reclen = (19 + name_len + 1 + 7) & !7;
        if written + reclen > count {
            break;
        }

        let mut rec = [0u8; 288];
        if reclen > rec.len() {
            break;
        }
        rec[0..8].copy_from_slice(&idx.to_le_bytes()); // d_ino
        rec[8..16].copy_from_slice(&(idx as i64).to_le_bytes()); // d_off
        rec[16..18].copy_from_slice(&(reclen as u16).to_le_bytes()); // d_reclen
        rec[18] = if is_dir { DT_DIR } else { DT_REG }; // d_type
        rec[19..19 + name_len].copy_from_slice(&name_buf[..name_len]);
        rec[19 + name_len] = 0;

        let Some(dst) = dirp.checked_add(written as u64) else {
            return -EFAULT;
        };
        if let Err(err) = ops.copy_to_user(dst, &rec[..reclen]) {
            return if written > 0 {
                written as i64
            } else {
                to_neg_errno(err)
            };
        }
        written += reclen;
        idx += 1;
    }

    written as i64
}

fn sys_faccessat(ops: &dyn SyscallHost, dirfd_raw: u64, path_ptr: u64, mode: u64) -> i64 {
    if (mode & !0x7) != 0 {
        return -EINVAL;
    }
    let mut path_buf = [0u8; MAX_PATH_LEN];
    let len = match copy_user_cstr(ops, path_ptr, &mut path_buf) {
        Ok(n) if n > 0 => n,
        Ok(_) => return -EINVAL,
        Err(e) => return e,
    };
    let Ok(path) = core::str::from_utf8(&path_buf[..len]) else {
        return -EINVAL;
    };
    let dirfd = dirfd_raw as i32;
    if !path.starts_with('/') && dirfd != AT_FDCWD {
        return -EBADF;
    }
    match ops.open_file(
        path,
        OpenFlags {
            read: true,
            write: false,
            create: false,
            truncate: false,
            directory: false,
            cloexec: false,
            nonblock: false,
            append: false,
        },
    ) {
        Ok(fd) => {
            let _ = ops.close_handle(fd);
            0
        }
        Err(err) => to_neg_errno(err),
    }
}

fn read_timespec_ns(ops: &dyn SyscallHost, ts_ptr: u64) -> Result<u64, i64> {
    if ts_ptr == 0 {
        return Err(-EFAULT);
    }
    let mut raw = [0u8; 16];
    ops.copy_from_user(&mut raw, ts_ptr).map_err(to_neg_errno)?;
    let sec = i64::from_le_bytes([
        raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
    ]);
    let nsec = i64::from_le_bytes([
        raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15],
    ]);
    if sec < 0 || !(0..1_000_000_000).contains(&nsec) {
        return Err(-EINVAL);
    }
    Ok((sec as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(nsec as u64))
}

fn sys_nanosleep(ops: &dyn SyscallHost, req_ptr: u64, rem_ptr: u64) -> i64 {
    let ns = match read_timespec_ns(ops, req_ptr) {
        Ok(v) => v,
        Err(e) => return e,
    };
    ops.sleep_ns(ns);
    if rem_ptr != 0 {
        let _ = ops.copy_to_user(rem_ptr, &[0u8; 16]);
    }
    0
}

fn sys_clock_nanosleep(
    ops: &dyn SyscallHost,
    clk_id: u64,
    flags: u64,
    req_ptr: u64,
    rem_ptr: u64,
) -> i64 {
    if clk_id != CLOCK_REALTIME && clk_id != CLOCK_MONOTONIC {
        return -EINVAL;
    }
    let req_ns = match read_timespec_ns(ops, req_ptr) {
        Ok(v) => v,
        Err(e) => return e,
    };
    // TIMER_ABSTIME = 1
    let sleep_dur = if flags == 1 {
        req_ns.saturating_sub(ops.monotonic_ns())
    } else if flags == 0 {
        req_ns
    } else {
        return -EINVAL;
    };
    ops.sleep_ns(sleep_dur);
    if rem_ptr != 0 && flags == 0 {
        let _ = ops.copy_to_user(rem_ptr, &[0u8; 16]);
    }
    0
}

fn do_poll(ops: &dyn SyscallHost, ufds_ptr: u64, nfds_raw: u64, timeout_ns: Option<u64>) -> i64 {
    let Ok(nfds) = usize::try_from(nfds_raw) else {
        return -EINVAL;
    };
    if nfds > 64 {
        return -EINVAL;
    }
    if nfds > 0 && ufds_ptr == 0 {
        return -EFAULT;
    }
    let mut fds = [PollFd {
        fd: -1,
        events: 0,
        revents: 0,
    }; 64];
    for (i, slot) in fds.iter_mut().take(nfds).enumerate() {
        let mut raw = [0u8; 8];
        if let Err(e) = ops.copy_from_user(&mut raw, ufds_ptr + (i * 8) as u64) {
            return to_neg_errno(e);
        }
        *slot = PollFd {
            fd: i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]),
            events: i16::from_le_bytes([raw[4], raw[5]]),
            revents: 0,
        };
    }

    let deadline = timeout_ns.map(|d| ops.monotonic_ns().saturating_add(d));
    loop {
        let mut ready_count = 0i64;
        for slot in fds.iter_mut().take(nfds) {
            slot.revents = 0;
            if slot.fd < 0 {
                continue;
            }
            match ops.poll_handle(slot.fd as u32) {
                Ok((r, w)) => {
                    if r && (slot.events & POLLIN) != 0 {
                        slot.revents |= POLLIN;
                    }
                    if w && (slot.events & POLLOUT) != 0 {
                        slot.revents |= POLLOUT;
                    }
                }
                Err(_) => {
                    slot.revents = POLLNVAL;
                }
            }
            if slot.revents != 0 {
                ready_count += 1;
            }
        }

        if ready_count > 0 {
            for (i, slot) in fds.iter().take(nfds).enumerate() {
                let mut raw = [0u8; 8];
                raw[0..4].copy_from_slice(&slot.fd.to_le_bytes());
                raw[4..6].copy_from_slice(&slot.events.to_le_bytes());
                raw[6..8].copy_from_slice(&slot.revents.to_le_bytes());
                if let Err(e) = ops.copy_to_user(ufds_ptr + (i * 8) as u64, &raw) {
                    return to_neg_errno(e);
                }
            }
            return ready_count;
        }

        match deadline {
            Some(dl) if ops.monotonic_ns() >= dl => {
                for (i, slot) in fds.iter().take(nfds).enumerate() {
                    let mut raw = [0u8; 8];
                    raw[0..4].copy_from_slice(&slot.fd.to_le_bytes());
                    raw[4..6].copy_from_slice(&slot.events.to_le_bytes());
                    raw[6..8].copy_from_slice(&0i16.to_le_bytes());
                    if let Err(e) = ops.copy_to_user(ufds_ptr + (i * 8) as u64, &raw) {
                        return to_neg_errno(e);
                    }
                }
                return 0;
            }
            _ => ops.sleep_ns(10_000_000),
        }
    }
}

fn sys_poll(ops: &dyn SyscallHost, ufds: u64, nfds: u64, timeout_raw: u64) -> i64 {
    let tmo_i32 = timeout_raw as i32;
    let tmo_ns = if tmo_i32 < 0 {
        None
    } else {
        Some((tmo_i32 as u64).saturating_mul(1_000_000))
    };
    do_poll(ops, ufds, nfds, tmo_ns)
}

fn sys_ppoll(ops: &dyn SyscallHost, ufds: u64, nfds: u64, tmo_ptr: u64) -> i64 {
    let tmo_ns = if tmo_ptr == 0 {
        None
    } else {
        match read_timespec_ns(ops, tmo_ptr) {
            Ok(ns) => Some(ns),
            Err(e) => return e,
        }
    };
    do_poll(ops, ufds, nfds, tmo_ns)
}

fn read_timeval_ns(ops: &dyn SyscallHost, ptr: u64) -> Result<u64, i64> {
    let mut raw = [0u8; 16];
    ops.copy_from_user(&mut raw, ptr).map_err(to_neg_errno)?;
    let sec = i64::from_le_bytes([
        raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
    ]);
    let usec = i64::from_le_bytes([
        raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15],
    ]);
    if sec < 0 || !(0..1_000_000).contains(&usec) {
        return Err(-EINVAL);
    }
    Ok((sec as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add((usec as u64).saturating_mul(1000)))
}

fn do_select(
    ops: &dyn SyscallHost,
    nfds_raw: u64,
    read_ptr: u64,
    write_ptr: u64,
    except_ptr: u64,
    timeout_ns: Option<u64>,
) -> i64 {
    let nfds_i32 = nfds_raw as i32;
    if !(0..=1024).contains(&nfds_i32) {
        return -EINVAL;
    }
    let nfds = nfds_i32 as usize;
    let byte_len = nfds.div_ceil(64) * 8;

    let mut r_in = [0u8; 128];
    let mut w_in = [0u8; 128];
    let mut e_in = [0u8; 128];
    if byte_len > 0 {
        if read_ptr != 0
            && let Err(e) = ops.copy_from_user(&mut r_in[..byte_len], read_ptr)
        {
            return to_neg_errno(e);
        }
        if write_ptr != 0
            && let Err(e) = ops.copy_from_user(&mut w_in[..byte_len], write_ptr)
        {
            return to_neg_errno(e);
        }
        if except_ptr != 0
            && let Err(e) = ops.copy_from_user(&mut e_in[..byte_len], except_ptr)
        {
            return to_neg_errno(e);
        }
    }

    let deadline = timeout_ns.map(|d| ops.monotonic_ns().saturating_add(d));
    loop {
        let mut r_out = [0u8; 128];
        let mut w_out = [0u8; 128];
        let e_out = [0u8; 128];
        let mut ready_bits = 0i64;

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
                return -EBADF;
            };
            if want_r && r {
                r_out[b_idx] |= bit;
                ready_bits += 1;
            }
            if want_w && w {
                w_out[b_idx] |= bit;
                ready_bits += 1;
            }
        }

        if ready_bits > 0 {
            if byte_len > 0 {
                if read_ptr != 0
                    && let Err(e) = ops.copy_to_user(read_ptr, &r_out[..byte_len])
                {
                    return to_neg_errno(e);
                }
                if write_ptr != 0
                    && let Err(e) = ops.copy_to_user(write_ptr, &w_out[..byte_len])
                {
                    return to_neg_errno(e);
                }
                if except_ptr != 0
                    && let Err(e) = ops.copy_to_user(except_ptr, &e_out[..byte_len])
                {
                    return to_neg_errno(e);
                }
            }
            return ready_bits;
        }

        if let Some(dl) = deadline
            && ops.monotonic_ns() >= dl
        {
            if byte_len > 0 {
                let zeros = [0u8; 128];
                if read_ptr != 0
                    && let Err(e) = ops.copy_to_user(read_ptr, &zeros[..byte_len])
                {
                    return to_neg_errno(e);
                }
                if write_ptr != 0
                    && let Err(e) = ops.copy_to_user(write_ptr, &zeros[..byte_len])
                {
                    return to_neg_errno(e);
                }
                if except_ptr != 0
                    && let Err(e) = ops.copy_to_user(except_ptr, &zeros[..byte_len])
                {
                    return to_neg_errno(e);
                }
            }
            return 0;
        }
        ops.sleep_ns(2_000_000);
    }
}

fn sys_select(
    ops: &dyn SyscallHost,
    nfds: u64,
    read_ptr: u64,
    write_ptr: u64,
    except_ptr: u64,
    tv_ptr: u64,
) -> i64 {
    let tmo_ns = if tv_ptr == 0 {
        None
    } else {
        match read_timeval_ns(ops, tv_ptr) {
            Ok(ns) => Some(ns),
            Err(e) => return e,
        }
    };
    do_select(ops, nfds, read_ptr, write_ptr, except_ptr, tmo_ns)
}

fn sys_pselect6(
    ops: &dyn SyscallHost,
    nfds: u64,
    read_ptr: u64,
    write_ptr: u64,
    except_ptr: u64,
    ts_ptr: u64,
) -> i64 {
    let tmo_ns = if ts_ptr == 0 {
        None
    } else {
        match read_timespec_ns(ops, ts_ptr) {
            Ok(ns) => Some(ns),
            Err(e) => return e,
        }
    };
    do_select(ops, nfds, read_ptr, write_ptr, except_ptr, tmo_ns)
}

const EFD_SEMAPHORE: u64 = 0x1;
const EFD_NONBLOCK: u64 = 0x800;
const EFD_CLOEXEC: u64 = 0x80000;
const EPOLL_CLOEXEC: u64 = 0x80000;

fn sys_eventfd2(ops: &dyn SyscallHost, initval_raw: u64, flags: u64) -> i64 {
    let allowed = EFD_SEMAPHORE | EFD_NONBLOCK | EFD_CLOEXEC;
    if (flags & !allowed) != 0 {
        return -EINVAL;
    }
    match ops.create_eventfd(
        initval_raw as u32,
        (flags & EFD_CLOEXEC) != 0,
        (flags & EFD_NONBLOCK) != 0,
        (flags & EFD_SEMAPHORE) != 0,
    ) {
        Ok(fd) => i64::from(fd),
        Err(e) => to_neg_errno(e),
    }
}

fn sys_epoll_create(ops: &dyn SyscallHost, size_raw: u64) -> i64 {
    if (size_raw as i32) <= 0 {
        return -EINVAL;
    }
    match ops.epoll_create(false) {
        Ok(fd) => i64::from(fd),
        Err(e) => to_neg_errno(e),
    }
}

fn sys_epoll_create1(ops: &dyn SyscallHost, flags: u64) -> i64 {
    if (flags & !EPOLL_CLOEXEC) != 0 {
        return -EINVAL;
    }
    match ops.epoll_create((flags & EPOLL_CLOEXEC) != 0) {
        Ok(fd) => i64::from(fd),
        Err(e) => to_neg_errno(e),
    }
}

/// Linux `x86_64` `struct epoll_event` is 12 bytes (`__EPOLL_PACKED`: `u32 events @ 0`, `u64 data @ 4`).
const EPOLL_EVENT_BYTES: usize = 12;

fn sys_epoll_ctl(
    ops: &dyn SyscallHost,
    epfd_raw: u64,
    op_raw: u64,
    fd_raw: u64,
    ev_ptr: u64,
) -> i64 {
    let epfd = epfd_raw as i32;
    let fd = fd_raw as i32;
    let op = op_raw as u32;
    if epfd < 0 || fd < 0 {
        return -EBADF;
    }
    if epfd == fd {
        return -EINVAL;
    }
    let (events, user_data) = if op == 2 {
        // EPOLL_CTL_DEL (2): event pointer may be NULL on Linux >= 2.6.9.
        (0u32, 0u64)
    } else if matches!(op, 1 | 3) {
        if ev_ptr == 0 {
            return -EFAULT;
        }
        let mut raw = [0u8; EPOLL_EVENT_BYTES];
        if let Err(e) = ops.copy_from_user(&mut raw, ev_ptr) {
            return to_neg_errno(e);
        }
        let ev = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
        let data = u64::from_le_bytes([
            raw[4], raw[5], raw[6], raw[7], raw[8], raw[9], raw[10], raw[11],
        ]);
        (ev, data)
    } else {
        return -EINVAL;
    };

    match ops.epoll_ctl(epfd as u32, op, fd as u32, events, user_data) {
        Ok(()) => 0,
        Err(e) => to_neg_errno(e),
    }
}

fn sys_epoll_wait(
    ops: &dyn SyscallHost,
    epfd_raw: u64,
    events_ptr: u64,
    maxevents_raw: u64,
    timeout_raw: u64,
) -> i64 {
    let epfd = epfd_raw as i32;
    if epfd < 0 {
        return -EBADF;
    }
    let max_ev = maxevents_raw as i32;
    if max_ev <= 0 {
        return -EINVAL;
    }
    if events_ptr == 0 {
        return -EFAULT;
    }
    let cap = (max_ev as usize).min(64);
    let tmo_i32 = timeout_raw as i32;
    let deadline = if tmo_i32 < 0 {
        None
    } else {
        Some(
            ops.monotonic_ns()
                .saturating_add((tmo_i32 as u64).saturating_mul(1_000_000)),
        )
    };

    let mut ready = [(0u32, 0u64); 64];
    loop {
        let n = match ops.epoll_collect(epfd as u32, &mut ready[..cap]) {
            Ok(c) => c,
            Err(e) => return to_neg_errno(e),
        };
        if n > 0 {
            for (i, &(ev, data)) in ready[..n].iter().enumerate() {
                let mut raw = [0u8; EPOLL_EVENT_BYTES];
                raw[0..4].copy_from_slice(&ev.to_le_bytes());
                raw[4..12].copy_from_slice(&data.to_le_bytes());
                let Some(dst) = events_ptr.checked_add((i * EPOLL_EVENT_BYTES) as u64) else {
                    return -EFAULT;
                };
                if let Err(e) = ops.copy_to_user(dst, &raw) {
                    return to_neg_errno(e);
                }
            }
            return n as i64;
        }
        if let Some(dl) = deadline
            && ops.monotonic_ns() >= dl
        {
            return 0;
        }
        ops.sleep_ns(2_000_000);
    }
}

const SA_ONSTACK: u64 = 0x0800_0000;
const SA_NODEFER: u64 = 0x4000_0000;
const SA_RESETHAND: u64 = 0x8000_0000;
const RT_SIGFRAME_BYTES: usize = 1104;
const USER_ADDR_MAX: u64 = 0x0000_7FFF_FFFF_FFFF;

/// Linux `x86_64` kernel `struct sigaction` (`arch/x86/include/uapi/asm/signal.h`, 32 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
struct KernelSigAction64 {
    sa_handler: u64,
    sa_flags: u64,
    sa_restorer: u64,
    sa_mask: u64,
}

const _: () = assert!(size_of::<KernelSigAction64>() == 32);
const _: () = assert!(offset_of!(KernelSigAction64, sa_restorer) == 16);
const _: () = assert!(offset_of!(KernelSigAction64, sa_mask) == 24);

/// Maps an x86_64 CPU exception vector (`0..32`) to `(posix_signal, si_code)`.
pub fn fault_vector_to_signal(vector: u8) -> (u8, i32) {
    match vector {
        0 => (8, 1),               // #DE -> SIGFPE (FPE_INTDIV)
        4 | 5 => (11, 1),          // #OF / #BR -> SIGSEGV
        6 => (4, 1),               // #UD -> SIGILL (ILL_ILLOPC)
        7 | 16 | 19 => (8, 7),     // #NM / #MF / #XM -> SIGFPE (FPE_FLTINV)
        17 => (7, 1),              // #AC -> SIGBUS (BUS_ADRALN)
        11 | 12 | 13 => (11, 128), // #NP / #SS / #GP -> SIGSEGV (SI_KERNEL)
        14 => (11, 1),             // #PF -> SIGSEGV (SEGV_MAPERR)
        _ => (11, 1),
    }
}

/// Pushes a verified 1104-byte Linux `x86_64` `rt_sigframe` onto the user stack
/// (or `sigaltstack` if `SA_ONSTACK` is active) and redirects `ctx` to `sa_handler`.
pub fn deliver_signal_to_context(
    ops: &dyn SyscallHost,
    sig: u8,
    si_code: i32,
    si_addr: u64,
    ctx: &mut SignalContext,
) -> SignalDisposition {
    if sig == 0 || sig > 64 {
        return SignalDisposition::Ignored;
    }
    if sig == 9 {
        return SignalDisposition::TerminateDefault(9);
    }
    let (handler, flags, restorer, sa_mask) = ops.get_sig_action(sig);
    if handler == 1 && sig != 19 {
        return SignalDisposition::Ignored;
    }
    if handler == 0 {
        if matches!(sig, 17 | 18 | 23 | 28) {
            return SignalDisposition::Ignored;
        }
        return SignalDisposition::TerminateDefault(sig);
    }
    if handler > USER_ADDR_MAX {
        return SignalDisposition::TerminateDefault(11);
    }

    let (ss_sp, ss_flags, ss_size) = ops.get_alt_stack();
    let on_alt = (ss_flags & 2) == 0
        && ss_sp != 0
        && ctx.rsp >= ss_sp
        && ctx.rsp < ss_sp.saturating_add(ss_size);
    let base_sp = if (flags & SA_ONSTACK) != 0 && (ss_flags & 2) == 0 && ss_sp != 0 && !on_alt {
        ss_sp.saturating_add(ss_size)
    } else {
        ctx.rsp.saturating_sub(128)
    };

    let uc_base = base_sp.saturating_sub(RT_SIGFRAME_BYTES as u64) & !0xFu64;
    let frame_sp = uc_base.saturating_sub(8);
    if frame_sp < 0x1000 || frame_sp.saturating_add(RT_SIGFRAME_BYTES as u64) > USER_ADDR_MAX {
        return SignalDisposition::TerminateDefault(11);
    }

    let old_mask = ops.get_sig_mask();
    let mut raw = [0u8; RT_SIGFRAME_BYTES];

    raw[0..8].copy_from_slice(&restorer.to_le_bytes());

    let uc = &mut raw[8..976];
    uc[16..24].copy_from_slice(&ss_sp.to_le_bytes());
    uc[24..28].copy_from_slice(&ss_flags.to_le_bytes());
    uc[32..40].copy_from_slice(&ss_size.to_le_bytes());

    let gregs: [u64; 23] = [
        ctx.r8,
        ctx.r9,
        ctx.r10,
        ctx.r11,
        ctx.r12,
        ctx.r13,
        ctx.r14,
        ctx.r15,
        ctx.rdi,
        ctx.rsi,
        ctx.rbp,
        ctx.rbx,
        ctx.rdx,
        ctx.rax,
        ctx.rcx,
        ctx.rsp,
        ctx.rip,
        ctx.rflags,
        0x002B_0000_0000_0023,
        ctx.err,
        ctx.trapno,
        old_mask,
        ctx.cr2,
    ];
    for (idx, &val) in gregs.iter().enumerate() {
        let off = 40 + idx * 8;
        uc[off..off + 8].copy_from_slice(&val.to_le_bytes());
    }
    uc[296..304].copy_from_slice(&old_mask.to_le_bytes());

    let si = &mut raw[976..1104];
    si[0..4].copy_from_slice(&(i32::from(sig)).to_le_bytes());
    si[8..12].copy_from_slice(&si_code.to_le_bytes());
    si[16..24].copy_from_slice(&si_addr.to_le_bytes());

    if ops.copy_to_user(frame_sp, &raw).is_err() {
        return SignalDisposition::TerminateDefault(11);
    }

    if (flags & SA_RESETHAND) != 0 {
        ops.set_sig_action(sig, (0, 0, 0, 0));
    }
    let unblockable = (1u64 << 8) | (1u64 << 18);
    let mut new_mask = old_mask | sa_mask;
    if (flags & SA_NODEFER) == 0 {
        new_mask |= 1u64 << (sig - 1);
    }
    ops.set_sig_mask(new_mask & !unblockable);

    ctx.rip = handler;
    ctx.rsp = frame_sp;
    ctx.rdi = u64::from(sig);
    ctx.rsi = frame_sp + 976;
    ctx.rdx = frame_sp + 8;
    ctx.rax = 0;
    SignalDisposition::DeliveredToUser
}

fn sys_rt_sigaction(
    ops: &dyn SyscallHost,
    sig: u64,
    act_ptr: u64,
    oact_ptr: u64,
    sigsetsize: u64,
) -> i64 {
    if sigsetsize != 8 || sig == 0 || sig > 64 || sig == 9 || sig == 19 {
        return -EINVAL;
    }
    let sig_u8 = sig as u8;
    if oact_ptr != 0 {
        let (h, fl, rest, mask) = ops.get_sig_action(sig_u8);
        let prev = KernelSigAction64 {
            sa_handler: h,
            sa_flags: fl,
            sa_restorer: rest,
            sa_mask: mask,
        };
        // SAFETY: `KernelSigAction64` is `#[repr(C)]` POD of 32 initialized bytes.
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (&prev as *const KernelSigAction64).cast::<u8>(),
                size_of::<KernelSigAction64>(),
            )
        };
        if let Err(e) = ops.copy_to_user(oact_ptr, bytes) {
            return to_neg_errno(e);
        }
    }
    if act_ptr != 0 {
        let mut raw = [0u8; 32];
        if let Err(e) = ops.copy_from_user(&mut raw, act_ptr) {
            return to_neg_errno(e);
        }
        let h = u64::from_le_bytes([
            raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
        ]);
        let fl = u64::from_le_bytes([
            raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15],
        ]);
        let rest = u64::from_le_bytes([
            raw[16], raw[17], raw[18], raw[19], raw[20], raw[21], raw[22], raw[23],
        ]);
        let mask = u64::from_le_bytes([
            raw[24], raw[25], raw[26], raw[27], raw[28], raw[29], raw[30], raw[31],
        ]);
        ops.set_sig_action(sig_u8, (h, fl, rest, mask));
    }
    0
}

fn sys_rt_sigreturn(ops: &dyn SyscallHost) -> i64 {
    let Some(caller) = ops.caller_signal_context() else {
        return -EFAULT;
    };
    let mut uc = [0u8; 304];
    if let Err(e) = ops.copy_from_user(&mut uc, caller.rsp) {
        return to_neg_errno(e);
    }
    let read_reg = |idx: usize| -> u64 {
        let o = 40 + idx * 8;
        u64::from_le_bytes([
            uc[o], uc[o + 1], uc[o + 2], uc[o + 3], uc[o + 4], uc[o + 5], uc[o + 6], uc[o + 7],
        ])
    };
    let restored_mask = u64::from_le_bytes([
        uc[296], uc[297], uc[298], uc[299], uc[300], uc[301], uc[302], uc[303],
    ]);
    let unblockable = (1u64 << 8) | (1u64 << 18);
    ops.set_sig_mask(restored_mask & !unblockable);

    let restored_rip = read_reg(16);
    let restored_rsp = read_reg(15);
    if restored_rip > USER_ADDR_MAX || restored_rsp > USER_ADDR_MAX || restored_rsp < 0x1000 {
        return -EFAULT;
    }
    let saved_efl = read_reg(17);
    let safe_rflags = (saved_efl & 0x0CD5) | (caller.rflags & !0x0CD5) | 0x0200;

    let restored = SignalContext {
        r8: read_reg(0),
        r9: read_reg(1),
        r10: read_reg(2),
        r11: read_reg(3),
        r12: read_reg(4),
        r13: read_reg(5),
        r14: read_reg(6),
        r15: read_reg(7),
        rdi: read_reg(8),
        rsi: read_reg(9),
        rbp: read_reg(10),
        rbx: read_reg(11),
        rdx: read_reg(12),
        rax: read_reg(13),
        rcx: read_reg(14),
        rsp: restored_rsp,
        rip: restored_rip,
        rflags: safe_rflags,
        err: read_reg(19),
        trapno: read_reg(20),
        cr2: read_reg(22),
    };
    match ops.sigreturn_restore(&restored) {
        Ok(()) => restored.rax as i64,
        Err(e) => to_neg_errno(e),
    }
}

fn sys_rt_sigprocmask(
    ops: &dyn SyscallHost,
    how: u64,
    set_ptr: u64,
    oldset_ptr: u64,
    sigsetsize: u64,
) -> i64 {
    if sigsetsize != 8 {
        return -EINVAL;
    }
    let old = ops.get_sig_mask();
    if oldset_ptr != 0 {
        if let Err(e) = ops.copy_to_user(oldset_ptr, &old.to_le_bytes()) {
            return to_neg_errno(e);
        }
    }
    if set_ptr != 0 {
        let mut raw = [0u8; 8];
        if let Err(e) = ops.copy_from_user(&mut raw, set_ptr) {
            return to_neg_errno(e);
        }
        // Never block SIGKILL(9) or SIGSTOP(19)
        let unblockable = (1u64 << 8) | (1u64 << 18);
        let arg = u64::from_le_bytes(raw) & !unblockable;
        let next = match how {
            0 => old | arg,  // SIG_BLOCK
            1 => old & !arg, // SIG_UNBLOCK
            2 => arg,        // SIG_SETMASK
            _ => return -EINVAL,
        };
        ops.set_sig_mask(next);
    }
    0
}

fn sys_kill(ops: &dyn SyscallHost, pid_raw: u64, sig_raw: u64) -> i64 {
    let pid_i64 = pid_raw as i64;
    if pid_i64 <= 0 || sig_raw > 64 {
        return if sig_raw > 64 { -EINVAL } else { -ESRCH };
    }
    let target_pid = pid_i64 as u64;
    let sig = sig_raw as u32;
    match ops.kill_process(target_pid, sig) {
        Ok(()) => 0,
        Err(HostError::NotFound) => -ESRCH,
        Err(e) => to_neg_errno(e),
    }
}

fn sys_truncate(ops: &dyn SyscallHost, path_ptr: u64, len_raw: u64) -> i64 {
    if (len_raw as i64) < 0 {
        return -EINVAL;
    }
    let mut buf = [0u8; MAX_PATH_LEN];
    let len = match copy_user_cstr(ops, path_ptr, &mut buf) {
        Ok(n) if n > 0 => n,
        Ok(_) => return -EINVAL,
        Err(e) => return e,
    };
    let Ok(path) = core::str::from_utf8(&buf[..len]) else {
        return -EINVAL;
    };
    match ops.truncate_path(path, len_raw) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_ftruncate(ops: &dyn SyscallHost, fd_raw: u64, len_raw: u64) -> i64 {
    if (len_raw as i64) < 0 {
        return -EINVAL;
    }
    let Some(fd) = parse_fd(fd_raw) else {
        return -EBADF;
    };
    match ops.truncate_handle(fd, len_raw) {
        Ok(()) => 0,
        Err(HostError::PermissionDenied) => -EINVAL,
        Err(err) => to_neg_errno(err),
    }
}

fn sys_renameat2(
    ops: &dyn SyscallHost,
    old_dfd_raw: u64,
    old_ptr: u64,
    new_dfd_raw: u64,
    new_ptr: u64,
    flags: u64,
) -> i64 {
    if (flags & !RENAME_NOREPLACE) != 0 {
        return -EINVAL;
    }
    let replace = (flags & RENAME_NOREPLACE) == 0;

    let mut old_buf = [0u8; MAX_PATH_LEN];
    let old_len = match copy_user_cstr(ops, old_ptr, &mut old_buf) {
        Ok(n) if n > 0 => n,
        Ok(_) => return -EINVAL,
        Err(e) => return e,
    };
    let Ok(old_path) = core::str::from_utf8(&old_buf[..old_len]) else {
        return -EINVAL;
    };
    if !old_path.starts_with('/') && (old_dfd_raw as i32) != AT_FDCWD {
        return -EBADF;
    }

    let mut new_buf = [0u8; MAX_PATH_LEN];
    let new_len = match copy_user_cstr(ops, new_ptr, &mut new_buf) {
        Ok(n) if n > 0 => n,
        Ok(_) => return -EINVAL,
        Err(e) => return e,
    };
    let Ok(new_path) = core::str::from_utf8(&new_buf[..new_len]) else {
        return -EINVAL;
    };
    if !new_path.starts_with('/') && (new_dfd_raw as i32) != AT_FDCWD {
        return -EBADF;
    }

    match ops.rename_path(old_path, new_path, replace) {
        Ok(()) => 0,
        Err(err) => to_neg_errno(err),
    }
}

pub fn dispatch(ops: &dyn SyscallHost, nr: u64, args: [u64; 6]) -> i64 {
    match nr {
        SYS_READ => sys_read(ops, args[0], args[1], args[2]),
        SYS_WRITE => sys_write(ops, args[0], args[1], args[2]),
        SYS_OPEN => sys_openat(ops, AT_FDCWD as i64 as u64, args[0], args[1]),
        SYS_CLOSE => sys_close(ops, args[0]),
        SYS_STAT | SYS_LSTAT => sys_newfstatat(ops, AT_FDCWD as i64 as u64, args[0], args[1], 0),
        SYS_FSTAT => sys_fstat(ops, args[0], args[1]),
        SYS_POLL => sys_poll(ops, args[0], args[1], args[2]),
        SYS_LSEEK => sys_lseek(ops, args[0], args[1], args[2]),
        SYS_MMAP => sys_mmap(ops, args[0], args[1], args[2], args[3], args[4], args[5]),
        SYS_MPROTECT => sys_mprotect(ops, args[0], args[1], args[2]),
        SYS_MUNMAP => sys_munmap(ops, args[0], args[1]),
        SYS_BRK => ops.brk(args[0]) as i64,
        SYS_RT_SIGACTION => sys_rt_sigaction(ops, args[0], args[1], args[2], args[3]),
        SYS_RT_SIGPROCMASK => sys_rt_sigprocmask(ops, args[0], args[1], args[2], args[3]),
        SYS_RT_SIGRETURN => sys_rt_sigreturn(ops),
        SYS_IOCTL => sys_ioctl(ops, args[0], args[1], args[2]),
        SYS_PREAD64 => sys_pread64(ops, args[0], args[1], args[2], args[3]),
        SYS_PWRITE64 => sys_pwrite64(ops, args[0], args[1], args[2], args[3]),
        SYS_READV => sys_readv(ops, args[0], args[1], args[2]),
        SYS_WRITEV => sys_writev(ops, args[0], args[1], args[2]),
        SYS_ACCESS => sys_faccessat(ops, AT_FDCWD as i64 as u64, args[0], args[1]),
        SYS_PIPE => sys_pipe2(ops, args[0], 0),
        SYS_SELECT => sys_select(ops, args[0], args[1], args[2], args[3], args[4]),
        SYS_SCHED_YIELD => {
            ops.sleep_ns(0);
            0
        }
        SYS_MREMAP => sys_mremap(ops, args[0], args[1], args[2], args[3], args[4]),
        SYS_MSYNC => sys_msync(ops, args[0], args[1], args[2]),
        SYS_MADVISE => {
            if (args[0] & ((PAGE_SIZE - 1) as u64)) != 0 {
                -EINVAL
            } else {
                0
            }
        }
        SYS_DUP => sys_dup(ops, args[0]),
        SYS_DUP2 => sys_dup2(ops, args[0], args[1]),
        SYS_NANOSLEEP => sys_nanosleep(ops, args[0], args[1]),
        SYS_GETPID => ops.current_pid() as i64,
        SYS_SOCKET => sys_socket(ops, args[0], args[1], args[2]),
        SYS_CONNECT => sys_connect(ops, args[0], args[1], args[2]),
        SYS_ACCEPT => sys_accept4(ops, args[0], args[1], args[2], 0),
        SYS_BIND => sys_bind(ops, args[0], args[1], args[2]),
        SYS_LISTEN => sys_listen(ops, args[0], args[1]),
        SYS_SENDTO => sys_sendto(ops, args[0], args[1], args[2], args[4], args[5]),
        SYS_RECVFROM => sys_recvfrom(ops, args[0], args[1], args[2], args[3], args[4], args[5]),
        SYS_GETSOCKNAME => sys_getsockname(ops, args[0], args[1], args[2]),
        SYS_GETPEERNAME => sys_getpeername(ops, args[0], args[1], args[2]),
        SYS_SHUTDOWN => sys_shutdown(ops, args[0], args[1]),
        SYS_CLONE => sys_clone(ops, args[0], args[1], args[2], args[3], args[4]),
        SYS_FORK => sys_fork(ops),
        SYS_EXECVE => sys_execve(ops, args[0], args[1], args[2]),
        SYS_WAIT4 => sys_wait4(ops, args[0], args[1], args[2]),
        SYS_KILL => sys_kill(ops, args[0], args[1]),
        SYS_TKILL => sys_tkill(ops, args[0], args[1]),
        SYS_TGKILL => sys_tgkill(ops, args[0], args[1], args[2]),
        SYS_UNAME => sys_uname(ops, args[0]),
        SYS_FCNTL => sys_fcntl(ops, args[0], args[1], args[2]),
        SYS_FLOCK => {
            if (args[0] as i64) < 0 {
                -EBADF
            } else {
                0
            }
        }
        SYS_FSYNC => sys_fsync(ops, args[0]),
        SYS_TRUNCATE => sys_truncate(ops, args[0], args[1]),
        SYS_FTRUNCATE => sys_ftruncate(ops, args[0], args[1]),
        SYS_GETCWD => sys_getcwd(ops, args[0], args[1]),
        SYS_CHDIR => sys_chdir(ops, args[0]),
        SYS_RENAME => sys_renameat2(
            ops,
            AT_FDCWD as i64 as u64,
            args[0],
            AT_FDCWD as i64 as u64,
            args[1],
            0,
        ),
        SYS_MKDIR => sys_mkdirat(ops, AT_FDCWD as i64 as u64, args[0]),
        SYS_RMDIR => sys_unlinkat(ops, AT_FDCWD as i64 as u64, args[0], AT_REMOVEDIR),
        SYS_UNLINK => sys_unlinkat(ops, AT_FDCWD as i64 as u64, args[0], 0),
        SYS_READLINK => sys_readlink(ops, args[0], args[1], args[2]),
        SYS_GETTIMEOFDAY => sys_gettimeofday(ops, args[0], args[1]),
        SYS_GETRLIMIT => sys_prlimit64(ops, args[0], args[1]),
        SYS_SYSINFO => sys_sysinfo(ops, args[0]),
        SYS_GETUID | SYS_GETGID | SYS_GETEUID | SYS_GETEGID => 0,
        SYS_SIGALTSTACK => sys_sigaltstack(ops, args[0], args[1]),
        SYS_SCHED_SETSCHEDULER => 0,
        SYS_PRCTL => sys_prctl(ops, args[0], args[1]),
        SYS_ARCH_PRCTL => sys_arch_prctl(ops, args[0], args[1]),
        SYS_GETTID => ops.current_tid() as i64,
        SYS_SET_TID_ADDRESS => {
            ops.set_clear_child_tid(args[0]);
            ops.current_tid() as i64
        }
        SYS_FUTEX => sys_futex(ops, args[0], args[1], args[2], args[3], args[4], args[5]),
        SYS_TIMERFD_CREATE => sys_timerfd_create(ops, args[0], args[1]),
        SYS_FALLOCATE => {
            // fallocate(fd, mode, offset, len): for mode == 0, ensure backing size >= offset + len.
            let mode = args[1];
            if mode != 0 && (mode & 1 /* FALLOC_FL_KEEP_SIZE */) == 0 {
                return -95; // -EOPNOTSUPP
            }
            let Some(new_size) = args[2].checked_add(args[3]) else {
                return -EINVAL;
            };
            if (mode & 1) != 0 {
                0
            } else {
                sys_ftruncate(ops, args[0], new_size)
            }
        }
        SYS_TIMERFD_SETTIME => sys_timerfd_settime(ops, args[0], args[1], args[2], args[3]),
        SYS_TIMERFD_GETTIME => sys_timerfd_gettime(ops, args[0], args[1]),
        SYS_INOTIFY_INIT => sys_inotify_init1(ops, 0),
        SYS_INOTIFY_INIT1 => sys_inotify_init1(ops, args[0]),
        SYS_INOTIFY_ADD_WATCH => sys_inotify_add_watch(ops, args[0], args[1], args[2]),
        SYS_INOTIFY_RM_WATCH => sys_inotify_rm_watch(ops, args[0], args[1]),
        SYS_SCHED_SETAFFINITY => 0,
        SYS_SCHED_GETAFFINITY => sys_sched_getaffinity(ops, args[0], args[1], args[2]),
        SYS_EPOLL_CREATE => sys_epoll_create(ops, args[0]),
        SYS_GETDENTS64 => sys_getdents64(ops, args[0], args[1], args[2]),
        SYS_CLOCK_GETTIME => sys_clock_gettime(ops, args[0], args[1]),
        SYS_CLOCK_NANOSLEEP => sys_clock_nanosleep(ops, args[0], args[1], args[2], args[3]),
        SYS_EPOLL_WAIT | SYS_EPOLL_PWAIT => {
            sys_epoll_wait(ops, args[0], args[1], args[2], args[3])
        }
        SYS_EPOLL_CTL => sys_epoll_ctl(ops, args[0], args[1], args[2], args[3]),
        SYS_OPENAT => sys_openat(ops, args[0], args[1], args[2]),
        SYS_MKDIRAT => sys_mkdirat(ops, args[0], args[1]),
        SYS_NEWFSTATAT => sys_newfstatat(ops, args[0], args[1], args[2], args[3]),
        SYS_UNLINKAT => sys_unlinkat(ops, args[0], args[1], args[2]),
        SYS_RENAMEAT => sys_renameat2(ops, args[0], args[1], args[2], args[3], 0),
        SYS_READLINKAT => sys_readlinkat(ops, args[0], args[1], args[2], args[3]),
        SYS_FACCESSAT => sys_faccessat(ops, args[0], args[1], args[2]),
        SYS_PSELECT6 => sys_pselect6(ops, args[0], args[1], args[2], args[3], args[4]),
        SYS_PPOLL => sys_ppoll(ops, args[0], args[1], args[2]),
        SYS_SET_ROBUST_LIST => sys_set_robust_list(args[1]),
        SYS_EVENTFD => sys_eventfd2(ops, args[0], 0),
        SYS_ACCEPT4 => sys_accept4(ops, args[0], args[1], args[2], args[3]),
        SYS_SENDMSG => sys_sendmsg(ops, args[0], args[1], args[2]),
        SYS_RECVMSG => sys_recvmsg(ops, args[0], args[1], args[2]),
        SYS_SOCKETPAIR => sys_socketpair(ops, args[0], args[1], args[2], args[3]),
        SYS_SETSOCKOPT => 0,
        SYS_GETSOCKOPT => sys_getsockopt(ops, args[0], args[1], args[2], args[3], args[4]),
        SYS_CHMOD | SYS_FCHMOD | SYS_CHOWN | SYS_FCHOWN => 0,
        SYS_UMASK => 0o022,
        SYS_GETPPID => 1,
        SYS_GETPGRP | SYS_SETSID => ops.current_pid() as i64,
        SYS_MEMFD_CREATE => sys_memfd_create(ops, args[0], args[1]),
        SYS_EVENTFD2 => sys_eventfd2(ops, args[0], args[1]),
        SYS_EPOLL_CREATE1 => sys_epoll_create1(ops, args[0]),
        SYS_DUP3 => sys_dup3(ops, args[0], args[1], args[2]),
        SYS_PIPE2 => sys_pipe2(ops, args[0], args[1]),
        SYS_PRLIMIT64 => sys_prlimit64(ops, args[1], args[3]),
        SYS_RENAMEAT2 => sys_renameat2(ops, args[0], args[1], args[2], args[3], args[4]),
        SYS_GETRANDOM => sys_getrandom(ops, args[0], args[1]),
        SYS_RSEQ => -ENOSYS,
        SYS_EXIT => {
            let status = (args[0] as i32) & 0xFF;
            ops.exit_thread(status);
        }
        SYS_EXIT_GROUP => {
            let status = (args[0] as i32) & 0xFF;
            ops.exit_process(status);
        }
        _ => -ENOSYS,
    }
}
