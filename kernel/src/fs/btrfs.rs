//! Btrfs primary superblock parser and probe (`0x10000` offset, `_BHRfS_M` magic).

use alloc::string::String;
use core::mem::{offset_of, size_of};

use crate::drivers::virtio_blk;
use crate::error::KernelError;

pub const BTRFS_SUPER_OFFSET: u64 = 0x10000;
pub const BTRFS_SUPER_SIZE: usize = 4096;
pub const BTRFS_MAGIC: &[u8; 8] = b"_BHRfS_M";

#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct BtrfsSuperblockRaw {
    pub csum: [u8; 32],
    pub fsid: [u8; 16],
    pub bytenr: u64,
    pub flags: u64,
    pub magic: [u8; 8],
    pub generation: u64,
    pub root: u64,
    pub chunk_root: u64,
    pub log_root: u64,
    pub log_root_transid: u64,
    pub total_bytes: u64,
    pub bytes_used: u64,
    pub root_dir_objectid: u64,
    pub num_devices: u64,
    pub sectorsize: u32,
    pub nodesize: u32,
    pub unused_leafsize: u32,
    pub stripesize: u32,
    pub sys_chunk_array_size: u32,
    pub chunk_root_generation: u64,
    pub compat_flags: u64,
    pub compat_ro_flags: u64,
    pub incompat_flags: u64,
    pub csum_type: u16,
    pub root_level: u8,
    pub chunk_root_level: u8,
    pub log_root_level: u8,
    pub dev_item: [u8; 98],
    pub label: [u8; 256],
}

const _: () = assert!(offset_of!(BtrfsSuperblockRaw, fsid) == 32);
const _: () = assert!(offset_of!(BtrfsSuperblockRaw, magic) == 64);
const _: () = assert!(offset_of!(BtrfsSuperblockRaw, generation) == 72);
const _: () = assert!(offset_of!(BtrfsSuperblockRaw, root) == 80);
const _: () = assert!(offset_of!(BtrfsSuperblockRaw, chunk_root) == 88);
const _: () = assert!(offset_of!(BtrfsSuperblockRaw, total_bytes) == 112);
const _: () = assert!(offset_of!(BtrfsSuperblockRaw, sectorsize) == 144);
const _: () = assert!(offset_of!(BtrfsSuperblockRaw, nodesize) == 148);
const _: () = assert!(offset_of!(BtrfsSuperblockRaw, label) == 299);
const _: () = assert!(size_of::<BtrfsSuperblockRaw>() == 555);

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct BtrfsInfo {
    pub generation: u64,
    pub total_bytes: u64,
    pub sectorsize: u32,
    pub nodesize: u32,
    pub label: String,
}

/// Parses a 4 KiB buffer read from offset `0x10000` of a block device.
pub fn parse_superblock(buf: &[u8]) -> Result<BtrfsInfo, KernelError> {
    if buf.len() < size_of::<BtrfsSuperblockRaw>() {
        return Err(KernelError::InvalidArgument);
    }
    if &buf[64..72] != BTRFS_MAGIC {
        return Err(KernelError::NotFound);
    }
    // SAFETY: `buf.len() >= size_of::<BtrfsSuperblockRaw>()` and `read_unaligned`
    // avoids alignment requirements on the input slice.
    let sb = unsafe { core::ptr::read_unaligned(buf.as_ptr() as *const BtrfsSuperblockRaw) };
    let label_end = sb
        .label
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(sb.label.len());
    let label = String::from_utf8_lossy(&sb.label[..label_end]).into_owned();
    Ok(BtrfsInfo {
        generation: sb.generation,
        total_bytes: sb.total_bytes,
        sectorsize: sb.sectorsize,
        nodesize: sb.nodesize,
        label,
    })
}

/// Probes `dev_idx` for a valid primary Btrfs superblock at offset `0x10000`.
#[allow(dead_code)]
pub fn probe_device(dev_idx: usize) -> Result<BtrfsInfo, KernelError> {
    let mut buf = [0u8; BTRFS_SUPER_SIZE];
    virtio_blk::read_sectors_dev(dev_idx, BTRFS_SUPER_OFFSET / 512, &mut buf)?;
    parse_superblock(&buf)
}

/// Verifies the Btrfs superblock parser on a synthetic valid superblock buffer.
pub fn self_test() -> Result<(), KernelError> {
    let mut buf = [0u8; BTRFS_SUPER_SIZE];
    buf[64..72].copy_from_slice(BTRFS_MAGIC);
    buf[72..80].copy_from_slice(&42u64.to_le_bytes()); // generation
    buf[112..120].copy_from_slice(&(16u64 * 1024 * 1024).to_le_bytes()); // total_bytes
    buf[144..148].copy_from_slice(&4096u32.to_le_bytes()); // sectorsize
    buf[148..152].copy_from_slice(&16384u32.to_le_bytes()); // nodesize
    let label = b"ROKET_BTRFS";
    buf[299..299 + label.len()].copy_from_slice(label);

    let info = parse_superblock(&buf)?;
    if info.generation != 42
        || info.sectorsize != 4096
        || info.nodesize != 16384
        || info.label != "ROKET_BTRFS"
    {
        return Err(KernelError::IoError);
    }
    Ok(())
}
