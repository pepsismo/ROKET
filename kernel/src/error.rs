use crate::mm::MmError;

/// ABI-agnostic kernel error type.
///
/// Subsystems (`linux`, `windows`, `macos`) translate `KernelError` into their
/// respective ABI error codes (`-errno`, `NTSTATUS`, BSD `errno` + `CF`) at
/// the syscall boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum KernelError {
    InvalidArgument,
    OutOfMemory,
    BadAddress,
    PermissionDenied,
    NotFound,
    AlreadyExists,
    WouldBlock,
    NotSupported,
    BadHandle,
    Busy,
    Interrupted,
    IoError,
    BrokenPipe,
    NotConnected,
    CrossDevice,
    TimedOut,
    Memory(MmError),
}

impl From<MmError> for KernelError {
    fn from(err: MmError) -> Self {
        match err {
            MmError::OutOfMemory => Self::OutOfMemory,
            MmError::InvalidAddress | MmError::UnalignedAddress => Self::BadAddress,
            MmError::AlreadyMapped => Self::AlreadyExists,
            MmError::NotMapped => Self::NotFound,
            MmError::WxViolation => Self::PermissionDenied,
            other => Self::Memory(other),
        }
    }
}
