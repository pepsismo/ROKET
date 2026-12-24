use crate::HostError;

pub const STATUS_SUCCESS: u32 = 0x0000_0000;
pub const STATUS_NOT_IMPLEMENTED: u32 = 0xC000_0002;
pub const STATUS_ACCESS_VIOLATION: u32 = 0xC000_0005;
pub const STATUS_INVALID_HANDLE: u32 = 0xC000_0008;
pub const STATUS_INVALID_PARAMETER: u32 = 0xC000_000D;
pub const STATUS_END_OF_FILE: u32 = 0xC000_0011;
pub const STATUS_NO_MEMORY: u32 = 0xC000_0017;
pub const STATUS_OBJECT_NAME_NOT_FOUND: u32 = 0xC000_0034;
pub const STATUS_OBJECT_NAME_COLLISION: u32 = 0xC000_0035;
pub const STATUS_DIRECTORY_NOT_EMPTY: u32 = 0xC000_0101;
pub const STATUS_PIPE_BROKEN: u32 = 0xC000_014B;
pub const STATUS_TIMEOUT: u32 = 0x0000_0102;

#[inline]
pub const fn from_host_error(err: HostError) -> u32 {
    match err {
        HostError::NotFound => STATUS_OBJECT_NAME_NOT_FOUND,
        HostError::AlreadyExists => STATUS_OBJECT_NAME_COLLISION,
        HostError::Busy => STATUS_DIRECTORY_NOT_EMPTY,
        HostError::BadHandle => STATUS_INVALID_HANDLE,
        HostError::BadAddress | HostError::PermissionDenied => STATUS_ACCESS_VIOLATION,
        HostError::InvalidArgument => STATUS_INVALID_PARAMETER,
        HostError::OutOfMemory => STATUS_NO_MEMORY,
        HostError::BrokenPipe => STATUS_PIPE_BROKEN,
        HostError::TimedOut => STATUS_TIMEOUT,
        HostError::NotSupported => STATUS_NOT_IMPLEMENTED,
    }
}
