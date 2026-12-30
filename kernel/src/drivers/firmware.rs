use alloc::format;
use alloc::vec::Vec;

use crate::error::KernelError;
use crate::fs::{ext4, fat32};

/// Neutral kernel firmware loader mirroring Linux `request_firmware()`.
/// Searches `/lib/firmware/<name>` on the root FAT32 volume first, then
/// `/lib/firmware/<name>` on the secondary ext4 volume if mounted.
#[allow(dead_code)]
pub fn request_firmware(name: &str) -> Result<Vec<u8>, KernelError> {
    if name.is_empty() || name.contains("..") {
        return Err(KernelError::InvalidArgument);
    }
    let rel = name.trim_start_matches('/');
    let fat_path = format!("/lib/firmware/{}", rel);
    if let Ok(data) = fat32::read_file(&fat_path) {
        return Ok(data);
    }
    if let Ok(data) = ext4::read_file(&fat_path) {
        return Ok(data);
    }
    Err(KernelError::NotFound)
}
