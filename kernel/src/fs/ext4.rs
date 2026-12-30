//! ABI-neutral read/write `ext4` filesystem driver supporting extent trees,
//! fast symlinks, directory listing, file creation, and in-place updates.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::mem::{offset_of, size_of};

use crate::drivers::virtio_blk;
use crate::error::KernelError;
use crate::sync::spinlock::SpinLock;

const EXT4_SUPER_OFFSET: u64 = 1024;
const EXT4_MAGIC: u16 = 0xEF53;
const EXT4_ROOT_INO: u32 = 2;
const EXT4_EXTENTS_FL: u32 = 0x0008_0000;
const EXT4_FEATURE_INCOMPAT_64BIT: u32 = 0x0080;
const EXT4_EXTENT_MAGIC: u16 = 0xF30A;

const S_IFMT: u16 = 0xF000;
const S_IFDIR: u16 = 0x4000;
const S_IFREG: u16 = 0x8000;
const S_IFLNK: u16 = 0xA000;

const EXT4_FT_REG_FILE: u8 = 1;
const EXT4_FT_DIR: u8 = 2;

#[repr(C)]
#[derive(Clone, Copy)]
struct Ext4ExtentHeader {
    eh_magic: u16,
    eh_entries: u16,
    eh_max: u16,
    eh_depth: u16,
    eh_generation: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Ext4Extent {
    ee_block: u32,
    ee_len: u16,
    ee_start_hi: u16,
    ee_start_lo: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Ext4ExtentIdx {
    ei_block: u32,
    ei_leaf_lo: u32,
    ei_leaf_hi: u16,
    ei_unused: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Ext4GroupDesc32 {
    bg_block_bitmap_lo: u32,
    bg_inode_bitmap_lo: u32,
    bg_inode_table_lo: u32,
    bg_free_blocks_count_lo: u16,
    bg_free_inodes_count_lo: u16,
    bg_used_dirs_count_lo: u16,
    bg_flags: u16,
    _reserved: [u8; 12],
}

const _: () = assert!(size_of::<Ext4ExtentHeader>() == 12);
const _: () = assert!(size_of::<Ext4Extent>() == 12);
const _: () = assert!(size_of::<Ext4ExtentIdx>() == 12);
const _: () = assert!(size_of::<Ext4GroupDesc32>() == 32);
const _: () = assert!(offset_of!(Ext4GroupDesc32, bg_inode_table_lo) == 8);
const _: () = assert!(offset_of!(Ext4GroupDesc32, bg_free_blocks_count_lo) == 12);
const _: () = assert!(offset_of!(Ext4GroupDesc32, bg_free_inodes_count_lo) == 14);

#[derive(Debug, Clone)]
pub struct Ext4Info {
    pub dev_idx: usize,
    pub block_size: u32,
    pub inode_size: u16,
    pub blocks_per_group: u32,
    pub inodes_per_group: u32,
    pub desc_size: u16,
    pub label: String,
}

struct Ext4State {
    info: Ext4Info,
}

static EXT4_FS: SpinLock<Option<Ext4State>> = SpinLock::new(None);

#[inline]
fn read_le16(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

#[inline]
fn read_le32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn write_le16(buf: &mut [u8], off: usize, val: u16) {
    buf[off..off + 2].copy_from_slice(&val.to_le_bytes());
}

#[inline]
fn write_le32(buf: &mut [u8], off: usize, val: u32) {
    buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
}

fn read_block(info: &Ext4Info, block_num: u64, out: &mut [u8]) -> Result<(), KernelError> {
    let bsz = info.block_size as usize;
    if out.len() < bsz {
        return Err(KernelError::InvalidArgument);
    }
    let sectors_per_block = (bsz / 512) as u64;
    virtio_blk::read_sectors_dev(info.dev_idx, block_num * sectors_per_block, &mut out[..bsz])
}

fn write_block(info: &Ext4Info, block_num: u64, data: &[u8]) -> Result<(), KernelError> {
    let bsz = info.block_size as usize;
    if data.len() < bsz {
        return Err(KernelError::InvalidArgument);
    }
    let sectors_per_block = (bsz / 512) as u64;
    virtio_blk::write_sectors_dev(info.dev_idx, block_num * sectors_per_block, &data[..bsz])
}

fn read_superblock_raw(dev_idx: usize) -> Result<[u8; 1024], KernelError> {
    let mut sb = [0u8; 1024];
    virtio_blk::read_sectors_dev(dev_idx, EXT4_SUPER_OFFSET / 512, &mut sb)?;
    Ok(sb)
}

fn write_superblock_raw(dev_idx: usize, sb: &[u8; 1024]) -> Result<(), KernelError> {
    virtio_blk::write_sectors_dev(dev_idx, EXT4_SUPER_OFFSET / 512, sb)
}

fn gdt_block_num(info: &Ext4Info) -> u64 {
    if info.block_size == 1024 { 2 } else { 1 }
}

fn read_group_desc(info: &Ext4Info, group: u32) -> Result<Ext4GroupDesc32, KernelError> {
    let mut blk = vec![0u8; info.block_size as usize];
    read_block(info, gdt_block_num(info), &mut blk)?;
    let off = (group as usize) * (info.desc_size as usize);
    if off + 32 > blk.len() {
        return Err(KernelError::InvalidArgument);
    }
    // SAFETY: `off + 32 <= blk.len()` and `read_unaligned` handles any alignment.
    Ok(unsafe { core::ptr::read_unaligned(blk.as_ptr().add(off) as *const Ext4GroupDesc32) })
}

fn write_group_desc(info: &Ext4Info, group: u32, desc: &Ext4GroupDesc32) -> Result<(), KernelError> {
    let mut blk = vec![0u8; info.block_size as usize];
    read_block(info, gdt_block_num(info), &mut blk)?;
    let off = (group as usize) * (info.desc_size as usize);
    if off + 32 > blk.len() {
        return Err(KernelError::InvalidArgument);
    }
    // SAFETY: `off + 32 <= blk.len()` and `write_unaligned` writes all 32 bytes cleanly.
    unsafe {
        core::ptr::write_unaligned(blk.as_mut_ptr().add(off) as *mut Ext4GroupDesc32, *desc);
    }
    write_block(info, gdt_block_num(info), &blk)
}

#[derive(Clone)]
struct InodeRaw {
    ino: u32,
    bytes: Vec<u8>,
}

impl InodeRaw {
    fn mode(&self) -> u16 {
        read_le16(&self.bytes, 0)
    }

    fn size(&self) -> u64 {
        u64::from(read_le32(&self.bytes, 4))
    }

    fn flags(&self) -> u32 {
        read_le32(&self.bytes, 32)
    }

    fn is_dir(&self) -> bool {
        (self.mode() & S_IFMT) == S_IFDIR
    }

    fn is_reg(&self) -> bool {
        (self.mode() & S_IFMT) == S_IFREG
    }

    fn is_symlink(&self) -> bool {
        (self.mode() & S_IFMT) == S_IFLNK
    }

    fn i_block(&self) -> &[u8] {
        &self.bytes[40..100]
    }
}

fn read_inode(info: &Ext4Info, ino: u32) -> Result<InodeRaw, KernelError> {
    if ino == 0 {
        return Err(KernelError::NotFound);
    }
    let idx = ino - 1;
    let group = idx / info.inodes_per_group;
    let local_idx = idx % info.inodes_per_group;
    let gd = read_group_desc(info, group)?;
    let byte_off = (local_idx as usize) * (info.inode_size as usize);
    let blk_num = u64::from(gd.bg_inode_table_lo) + (byte_off / (info.block_size as usize)) as u64;
    let in_blk_off = byte_off % (info.block_size as usize);

    let mut blk = vec![0u8; info.block_size as usize];
    read_block(info, blk_num, &mut blk)?;
    let isz = info.inode_size as usize;
    if in_blk_off + isz > blk.len() {
        return Err(KernelError::IoError);
    }
    Ok(InodeRaw {
        ino,
        bytes: blk[in_blk_off..in_blk_off + isz].to_vec(),
    })
}

fn write_inode(info: &Ext4Info, inode: &InodeRaw) -> Result<(), KernelError> {
    let idx = inode.ino - 1;
    let group = idx / info.inodes_per_group;
    let local_idx = idx % info.inodes_per_group;
    let gd = read_group_desc(info, group)?;
    let byte_off = (local_idx as usize) * (info.inode_size as usize);
    let blk_num = u64::from(gd.bg_inode_table_lo) + (byte_off / (info.block_size as usize)) as u64;
    let in_blk_off = byte_off % (info.block_size as usize);

    let mut blk = vec![0u8; info.block_size as usize];
    read_block(info, blk_num, &mut blk)?;
    let isz = info.inode_size as usize;
    if in_blk_off + isz > blk.len() || inode.bytes.len() < isz {
        return Err(KernelError::IoError);
    }
    blk[in_blk_off..in_blk_off + isz].copy_from_slice(&inode.bytes[..isz]);
    write_block(info, blk_num, &blk)
}

fn collect_extent_blocks(info: &Ext4Info, node: &[u8], out: &mut Vec<u64>, depth_guard: u8) -> Result<(), KernelError> {
    if node.len() < 12 || depth_guard > 8 {
        return Err(KernelError::IoError);
    }
    // SAFETY: `node.len() >= 12` and `read_unaligned` avoids alignment UB.
    let hdr = unsafe { core::ptr::read_unaligned(node.as_ptr() as *const Ext4ExtentHeader) };
    if hdr.eh_magic != EXT4_EXTENT_MAGIC {
        return Err(KernelError::IoError);
    }
    let count = hdr.eh_entries as usize;
    if 12 + count * 12 > node.len() {
        return Err(KernelError::IoError);
    }
    if hdr.eh_depth == 0 {
        for i in 0..count {
            let off = 12 + i * 12;
            // SAFETY: Bounds checked above.
            let ext = unsafe { core::ptr::read_unaligned(node.as_ptr().add(off) as *const Ext4Extent) };
            let len = if ext.ee_len > 32768 {
                (ext.ee_len - 32768) as u64
            } else {
                u64::from(ext.ee_len)
            };
            let start = (u64::from(ext.ee_start_hi) << 32) | u64::from(ext.ee_start_lo);
            for k in 0..len {
                out.push(start + k);
            }
        }
    } else {
        let mut child_blk = vec![0u8; info.block_size as usize];
        for i in 0..count {
            let off = 12 + i * 12;
            // SAFETY: Bounds checked above.
            let idx = unsafe { core::ptr::read_unaligned(node.as_ptr().add(off) as *const Ext4ExtentIdx) };
            let child_num = (u64::from(idx.ei_leaf_hi) << 32) | u64::from(idx.ei_leaf_lo);
            read_block(info, child_num, &mut child_blk)?;
            collect_extent_blocks(info, &child_blk, out, depth_guard + 1)?;
        }
    }
    Ok(())
}

fn inode_data_blocks(info: &Ext4Info, inode: &InodeRaw) -> Result<Vec<u64>, KernelError> {
    let mut blocks = Vec::new();
    let ib = inode.i_block();
    if (inode.flags() & EXT4_EXTENTS_FL) != 0 {
        collect_extent_blocks(info, ib, &mut blocks, 0)?;
    } else {
        for i in 0..12 {
            let b = read_le32(ib, i * 4);
            if b != 0 {
                blocks.push(u64::from(b));
            }
        }
    }
    Ok(blocks)
}

fn read_inode_bytes(info: &Ext4Info, inode: &InodeRaw) -> Result<Vec<u8>, KernelError> {
    let size = inode.size() as usize;
    if inode.is_symlink() && size <= 60 {
        return Ok(inode.i_block()[..size].to_vec());
    }
    let blocks = inode_data_blocks(info, inode)?;
    let bsz = info.block_size as usize;
    let mut out = Vec::with_capacity(size);
    let mut blk = vec![0u8; bsz];
    for blk_num in blocks {
        if out.len() >= size {
            break;
        }
        read_block(info, blk_num, &mut blk)?;
        let need = (size - out.len()).min(bsz);
        out.extend_from_slice(&blk[..need]);
    }
    Ok(out)
}

fn read_dir_entries(info: &Ext4Info, dir_inode: &InodeRaw) -> Result<Vec<(String, u32, u8)>, KernelError> {
    if !dir_inode.is_dir() {
        return Err(KernelError::InvalidArgument);
    }
    let data = read_inode_bytes(info, dir_inode)?;
    let mut out = Vec::new();
    let bsz = info.block_size as usize;
    let mut blk_off = 0usize;
    while blk_off < data.len() {
        let blk_end = (blk_off + bsz).min(data.len());
        let mut off = blk_off;
        while off + 8 <= blk_end {
            let ino = read_le32(&data, off);
            let rec_len = read_le16(&data, off + 4) as usize;
            let name_len = data[off + 6] as usize;
            let file_type = data[off + 7];
            if rec_len < 8 || off + rec_len > blk_end {
                break;
            }
            if ino != 0 && name_len > 0 && off + 8 + name_len <= blk_end {
                let name = String::from_utf8_lossy(&data[off + 8..off + 8 + name_len]).into_owned();
                out.push((name, ino, file_type));
            }
            off += rec_len;
        }
        blk_off += bsz;
    }
    Ok(out)
}

fn resolve_inode(info: &Ext4Info, rel_path: &str, follow_last_symlink: bool) -> Result<InodeRaw, KernelError> {
    let mut cur = read_inode(info, EXT4_ROOT_INO)?;
    let trimmed = rel_path.trim_matches('/');
    if trimmed.is_empty() {
        return Ok(cur);
    }
    let mut pending: Vec<String> = trimmed
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .map(String::from)
        .collect();
    let mut depth = 0usize;

    let mut idx = 0usize;
    while idx < pending.len() {
        let is_last = idx + 1 == pending.len();
        let comp = &pending[idx];
        if comp == ".." {
            let entries = read_dir_entries(info, &cur)?;
            let parent_ino = entries
                .iter()
                .find(|(n, _, _)| n == "..")
                .map(|(_, ino, _)| *ino)
                .unwrap_or(EXT4_ROOT_INO);
            cur = read_inode(info, parent_ino)?;
            idx += 1;
            continue;
        }
        let entries = read_dir_entries(info, &cur)?;
        let Some((_, child_ino, _)) = entries.iter().find(|(n, _, _)| n == comp) else {
            return Err(KernelError::NotFound);
        };
        cur = read_inode(info, *child_ino)?;
        if cur.is_symlink() && (!is_last || follow_last_symlink) {
            depth += 1;
            if depth > 8 {
                return Err(KernelError::InvalidArgument);
            }
            let target_bytes = read_inode_bytes(info, &cur)?;
            let target = String::from_utf8_lossy(&target_bytes).into_owned();
            let mut next_parts: Vec<String> = Vec::new();
            if target.starts_with('/') {
                cur = read_inode(info, EXT4_ROOT_INO)?;
            } else {
                // Keep directory before this symlink.
                let parent_entries = read_dir_entries(info, &read_inode(info, EXT4_ROOT_INO)?)?;
                let _ = parent_entries;
                // Re-walk up to `idx` from root to stay exact on relative symlinks.
                cur = read_inode(info, EXT4_ROOT_INO)?;
                for prev in &pending[..idx] {
                    if prev == "." {
                        continue;
                    }
                    let pe = read_dir_entries(info, &cur)?;
                    let Some((_, pino, _)) = pe.iter().find(|(n, _, _)| n == prev) else {
                        return Err(KernelError::NotFound);
                    };
                    cur = read_inode(info, *pino)?;
                }
            }
            for seg in target.split('/') {
                if !seg.is_empty() && seg != "." {
                    next_parts.push(String::from(seg));
                }
            }
            for rest in &pending[idx + 1..] {
                next_parts.push(rest.clone());
            }
            pending = next_parts;
            idx = 0;
            continue;
        }
        idx += 1;
    }
    Ok(cur)
}

fn alloc_free_bit(bitmap: &mut [u8], max_bits: usize, min_bit: usize) -> Option<usize> {
    for bit in min_bit..max_bits {
        let byte = bit / 8;
        let mask = 1u8 << (bit % 8);
        if byte < bitmap.len() && (bitmap[byte] & mask) == 0 {
            bitmap[byte] |= mask;
            return Some(bit);
        }
    }
    None
}

fn add_dir_entry(info: &Ext4Info, dir_inode: &InodeRaw, child_ino: u32, name: &str, file_type: u8) -> Result<(), KernelError> {
    let blocks = inode_data_blocks(info, dir_inode)?;
    let bsz = info.block_size as usize;
    let name_bytes = name.as_bytes();
    let needed = (8 + name_bytes.len() + 3) & !3;

    for blk_num in blocks {
        let mut blk = vec![0u8; bsz];
        read_block(info, blk_num, &mut blk)?;
        let mut off = 0usize;
        while off + 8 <= bsz {
            let ino = read_le32(&blk, off);
            let rec_len = read_le16(&blk, off + 4) as usize;
            let nlen = blk[off + 6] as usize;
            if rec_len < 8 || off + rec_len > bsz {
                break;
            }
            let actual = if ino == 0 { 0 } else { (8 + nlen + 3) & !3 };
            let free_space = rec_len.saturating_sub(actual);
            if free_space >= needed {
                let new_off = if ino == 0 {
                    off
                } else {
                    write_le16(&mut blk, off + 4, actual as u16);
                    off + actual
                };
                write_le32(&mut blk, new_off, child_ino);
                write_le16(&mut blk, new_off + 4, (rec_len - (new_off - off)) as u16);
                blk[new_off + 6] = name_bytes.len() as u8;
                blk[new_off + 7] = file_type;
                blk[new_off + 8..new_off + 8 + name_bytes.len()].copy_from_slice(name_bytes);
                return write_block(info, blk_num, &blk);
            }
            off += rec_len;
        }
    }
    Err(KernelError::OutOfMemory)
}

/// Mounts the ext4 filesystem on VirtIO-blk device `dev_idx`.
pub fn mount(dev_idx: usize) -> Result<Ext4Info, KernelError> {
    let sb = read_superblock_raw(dev_idx)?;
    let magic = read_le16(&sb, 56);
    if magic != EXT4_MAGIC {
        return Err(KernelError::NotFound);
    }
    let log_bsz = read_le32(&sb, 24);
    let block_size = 1024u32.checked_shl(log_bsz).ok_or(KernelError::IoError)?;
    let blocks_per_group = read_le32(&sb, 32);
    let inodes_per_group = read_le32(&sb, 40);
    let raw_inode_size = read_le16(&sb, 88);
    let inode_size = if raw_inode_size == 0 { 128 } else { raw_inode_size };
    let incompat = read_le32(&sb, 96);
    let raw_desc_size = read_le16(&sb, 254);
    let desc_size = if (incompat & EXT4_FEATURE_INCOMPAT_64BIT) != 0 && raw_desc_size >= 64 {
        raw_desc_size
    } else {
        32
    };
    let label_raw = &sb[120..136];
    let label_end = label_raw.iter().position(|&b| b == 0).unwrap_or(16);
    let label = String::from_utf8_lossy(&label_raw[..label_end]).into_owned();

    let info = Ext4Info {
        dev_idx,
        block_size,
        inode_size,
        blocks_per_group,
        inodes_per_group,
        desc_size,
        label,
    };
    *EXT4_FS.lock_irqsave() = Some(Ext4State { info: info.clone() });
    Ok(info)
}

pub fn is_mounted() -> bool {
    EXT4_FS.lock_irqsave().is_some()
}

pub fn is_dir(rel_path: &str) -> bool {
    let guard = EXT4_FS.lock_irqsave();
    let Some(state) = guard.as_ref() else {
        return false;
    };
    resolve_inode(&state.info, rel_path, true).is_ok_and(|ino| ino.is_dir())
}

pub fn list_dir(rel_path: &str) -> Result<Vec<(String, bool)>, KernelError> {
    let guard = EXT4_FS.lock_irqsave();
    let state = guard.as_ref().ok_or(KernelError::NotFound)?;
    let dir_ino = resolve_inode(&state.info, rel_path, true)?;
    let entries = read_dir_entries(&state.info, &dir_ino)?;
    let mut out = Vec::new();
    for (name, _ino, ft) in entries {
        if name == "." || name == ".." {
            continue;
        }
        out.push((name, ft == EXT4_FT_DIR));
    }
    Ok(out)
}

pub fn read_file(rel_path: &str) -> Result<Vec<u8>, KernelError> {
    let guard = EXT4_FS.lock_irqsave();
    let state = guard.as_ref().ok_or(KernelError::NotFound)?;
    let ino = resolve_inode(&state.info, rel_path, true)?;
    if ino.is_dir() {
        return Err(KernelError::InvalidArgument);
    }
    read_inode_bytes(&state.info, &ino)
}

pub fn readlink(rel_path: &str) -> Result<String, KernelError> {
    let guard = EXT4_FS.lock_irqsave();
    let state = guard.as_ref().ok_or(KernelError::NotFound)?;
    let ino = resolve_inode(&state.info, rel_path, false)?;
    if !ino.is_symlink() {
        return Err(KernelError::InvalidArgument);
    }
    let bytes = read_inode_bytes(&state.info, &ino)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn write_file(rel_path: &str, data: &[u8]) -> Result<(), KernelError> {
    let guard = EXT4_FS.lock_irqsave();
    let state = guard.as_ref().ok_or(KernelError::NotFound)?;
    let info = &state.info;
    let bsz = info.block_size as usize;

    // Existing file: update in-place if content fits within its currently allocated blocks.
    if let Ok(mut existing) = resolve_inode(info, rel_path, true) {
        if !existing.is_reg() {
            return Err(KernelError::InvalidArgument);
        }
        let blocks = inode_data_blocks(info, &existing)?;
        let cap = blocks.len() * bsz;
        if data.len() > cap {
            return Err(KernelError::NotSupported);
        }
        let mut blk = vec![0u8; bsz];
        let mut off = 0usize;
        for blk_num in blocks {
            if off >= data.len() {
                break;
            }
            blk.fill(0);
            let n = (data.len() - off).min(bsz);
            blk[..n].copy_from_slice(&data[off..off + n]);
            write_block(info, blk_num, &blk)?;
            off += n;
        }
        write_le32(&mut existing.bytes, 4, data.len() as u32);
        return write_inode(info, &existing);
    }

    // New regular file (single block in group 0, clean extent leaf + dir entry).
    if data.len() > bsz {
        return Err(KernelError::NotSupported);
    }
    let trimmed = rel_path.trim_matches('/');
    let (parent_path, file_name) = match trimmed.rsplit_once('/') {
        Some((p, n)) => (p, n),
        None => ("", trimmed),
    };
    if file_name.is_empty() || file_name.len() > 255 {
        return Err(KernelError::InvalidArgument);
    }
    let parent_ino = resolve_inode(info, parent_path, true)?;
    if !parent_ino.is_dir() {
        return Err(KernelError::InvalidArgument);
    }

    let mut gd = read_group_desc(info, 0)?;
    if gd.bg_free_inodes_count_lo == 0 || gd.bg_free_blocks_count_lo == 0 {
        return Err(KernelError::OutOfMemory);
    }

    let mut ibitmap = vec![0u8; bsz];
    read_block(info, u64::from(gd.bg_inode_bitmap_lo), &mut ibitmap)?;
    let ino_bit = alloc_free_bit(&mut ibitmap, info.inodes_per_group as usize, 11)
        .ok_or(KernelError::OutOfMemory)?;
    let new_ino_num = (ino_bit as u32) + 1;

    let mut bbitmap = vec![0u8; bsz];
    read_block(info, u64::from(gd.bg_block_bitmap_lo), &mut bbitmap)?;
    let blk_bit = alloc_free_bit(&mut bbitmap, info.blocks_per_group as usize, 0)
        .ok_or(KernelError::OutOfMemory)?;
    let new_blk_num = blk_bit as u32;

    write_block(info, u64::from(gd.bg_inode_bitmap_lo), &ibitmap)?;
    write_block(info, u64::from(gd.bg_block_bitmap_lo), &bbitmap)?;

    let mut data_blk = vec![0u8; bsz];
    data_blk[..data.len()].copy_from_slice(data);
    write_block(info, u64::from(new_blk_num), &data_blk)?;

    let mut ibytes = vec![0u8; info.inode_size as usize];
    write_le16(&mut ibytes, 0, S_IFREG | 0o644); // i_mode
    write_le32(&mut ibytes, 4, data.len() as u32); // i_size_lo
    write_le16(&mut ibytes, 26, 1); // i_links_count
    write_le32(&mut ibytes, 28, info.block_size / 512); // i_blocks_lo (512-byte sectors)
    write_le32(&mut ibytes, 32, EXT4_EXTENTS_FL); // i_flags

    // Depth-0 extent tree inside i_block[40..100].
    let hdr = Ext4ExtentHeader {
        eh_magic: EXT4_EXTENT_MAGIC,
        eh_entries: 1,
        eh_max: 4,
        eh_depth: 0,
        eh_generation: 0,
    };
    let ext = Ext4Extent {
        ee_block: 0,
        ee_len: 1,
        ee_start_hi: 0,
        ee_start_lo: new_blk_num,
    };
    // SAFETY: `ibytes` has at least 128 bytes; offsets 40 and 52 are within `i_block`.
    unsafe {
        core::ptr::write_unaligned(ibytes.as_mut_ptr().add(40) as *mut Ext4ExtentHeader, hdr);
        core::ptr::write_unaligned(ibytes.as_mut_ptr().add(52) as *mut Ext4Extent, ext);
    }

    write_inode(
        info,
        &InodeRaw {
            ino: new_ino_num,
            bytes: ibytes,
        },
    )?;

    add_dir_entry(info, &parent_ino, new_ino_num, file_name, EXT4_FT_REG_FILE)?;

    gd.bg_free_inodes_count_lo -= 1;
    gd.bg_free_blocks_count_lo -= 1;
    write_group_desc(info, 0, &gd)?;

    let mut sb = read_superblock_raw(info.dev_idx)?;
    let s_free_blocks = read_le32(&sb, 12).saturating_sub(1);
    let s_free_inodes = read_le32(&sb, 16).saturating_sub(1);
    write_le32(&mut sb, 12, s_free_blocks);
    write_le32(&mut sb, 16, s_free_inodes);
    write_superblock_raw(info.dev_idx, &sb)?;

    Ok(())
}
