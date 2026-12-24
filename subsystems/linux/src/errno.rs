use crate::HostError;

pub const ENOENT: i64 = 2;
pub const ESRCH: i64 = 3;
pub const EBADF: i64 = 9;
pub const ECHILD: i64 = 10;
pub const EAGAIN: i64 = 11;
pub const ENOMEM: i64 = 12;
pub const EACCES: i64 = 13;
pub const EFAULT: i64 = 14;
pub const EEXIST: i64 = 17;
pub const EXDEV: i64 = 18;
pub const ENOTDIR: i64 = 20;
pub const EISDIR: i64 = 21;
pub const EINVAL: i64 = 22;
pub const ENOTTY: i64 = 25;
pub const ESPIPE: i64 = 29;
pub const EPIPE: i64 = 32;
pub const ERANGE: i64 = 34;
pub const ENOSYS: i64 = 38;
pub const ENOTEMPTY: i64 = 39;
pub const ENOTCONN: i64 = 107;
pub const ETIMEDOUT: i64 = 110;

#[inline]
pub const fn to_neg_errno(err: HostError) -> i64 {
    match err {
        HostError::NotFound => -ENOENT,
        HostError::AlreadyExists => -EEXIST,
        HostError::Busy => -ENOTEMPTY,
        HostError::CrossDevice => -EXDEV,
        HostError::IsDirectory => -EISDIR,
        HostError::NotDirectory => -ENOTDIR,
        HostError::NoChild => -ECHILD,
        HostError::BadHandle => -EBADF,
        HostError::WouldBlock => -EAGAIN,
        HostError::OutOfMemory => -ENOMEM,
        HostError::PermissionDenied => -EACCES,
        HostError::BadAddress => -EFAULT,
        HostError::InvalidArgument => -EINVAL,
        HostError::BrokenPipe => -EPIPE,
        HostError::NotConnected => -ENOTCONN,
        HostError::TimedOut => -ETIMEDOUT,
        HostError::NotSupported => -ENOSYS,
    }
}
