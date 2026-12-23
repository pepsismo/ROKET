use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::drivers::virtio_blk::{self, SECTOR_SIZE};
use crate::error::KernelError;
use crate::sync::spinlock::SpinLock;

const ATTR_DIRECTORY: u8 = 0x10;
const ATTR_ARCHIVE: u8 = 0x20;
const ATTR_LFN: u8 = 0x0F;
const FAT32_EOC: u32 = 0x0FFF_FFF8;
const FAT32_EOC_MARK: u32 = 0x0FFF_FFFF;

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct Fat32Volume {
    pub part_lba: u64,
    pub bytes_per_sector: u16,
    pub sectors_per_cluster: u8,
    pub reserved_sectors: u16,
    pub num_fats: u8,
    pub fat_size_sectors: u32,
    pub root_cluster: u32,
    pub fat_start_lba: u64,
    pub data_start_lba: u64,
    pub total_clusters: u32,
}

#[derive(Debug, Clone, Copy)]
struct DirEntry {
    first_cluster: u32,
    size: u32,
    is_dir: bool,
    /// Cluster containing the 32-byte 8.3 directory entry.
    entry_cluster: u32,
    /// Byte offset (multiple of 32) inside `entry_cluster`.
    entry_offset: usize,
}

static ROOT_VOLUME: SpinLock<Option<Fat32Volume>> = SpinLock::new(None);

fn read_le_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn read_le_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn write_le_u16(b: &mut [u8], off: usize, val: u16) {
    let bytes = val.to_le_bytes();
    b[off] = bytes[0];
    b[off + 1] = bytes[1];
}

fn write_le_u32(b: &mut [u8], off: usize, val: u32) {
    let bytes = val.to_le_bytes();
    b[off] = bytes[0];
    b[off + 1] = bytes[1];
    b[off + 2] = bytes[2];
    b[off + 3] = bytes[3];
}

fn parse_bpb(sector: &[u8; SECTOR_SIZE], part_lba: u64) -> Option<Fat32Volume> {
    if read_le_u16(sector, 510) != 0xAA55 {
        return None;
    }
    let bytes_per_sector = read_le_u16(sector, 11);
    let sectors_per_cluster = sector[13];
    let reserved_sectors = read_le_u16(sector, 14);
    let num_fats = sector[16];
    let fat_size_16 = read_le_u16(sector, 22);
    let fat_size_32 = read_le_u32(sector, 36);
    let root_cluster = read_le_u32(sector, 44);

    if bytes_per_sector != SECTOR_SIZE as u16
        || sectors_per_cluster == 0
        || !sectors_per_cluster.is_power_of_two()
        || reserved_sectors == 0
        || num_fats == 0
        || fat_size_16 != 0
        || fat_size_32 == 0
        || root_cluster < 2
    {
        return None;
    }

    let total_sectors_16 = u32::from(read_le_u16(sector, 19));
    let total_sectors_32 = read_le_u32(sector, 32);
    let total_sectors = if total_sectors_16 != 0 {
        total_sectors_16
    } else {
        total_sectors_32
    };

    let fat_start_lba = part_lba + u64::from(reserved_sectors);
    let data_offset_sectors =
        u64::from(reserved_sectors) + u64::from(num_fats) * u64::from(fat_size_32);
    let data_start_lba = part_lba + data_offset_sectors;
    let data_sectors = u64::from(total_sectors).saturating_sub(data_offset_sectors);
    let total_clusters = (data_sectors / u64::from(sectors_per_cluster)) as u32;

    Some(Fat32Volume {
        part_lba,
        bytes_per_sector,
        sectors_per_cluster,
        reserved_sectors,
        num_fats,
        fat_size_sectors: fat_size_32,
        root_cluster,
        fat_start_lba,
        data_start_lba,
        total_clusters,
    })
}

/// Mounts the FAT32 filesystem from the VirtIO-blk device (supports both
/// superfloppy FAT32 at LBA 0 and MBR-partitioned FAT32).
pub fn mount_root() -> Result<Fat32Volume, KernelError> {
    let mut sector0 = [0u8; SECTOR_SIZE];
    virtio_blk::read_sectors(0, &mut sector0)?;

    if let Some(vol) = parse_bpb(&sector0, 0) {
        *ROOT_VOLUME.lock_irqsave() = Some(vol);
        return Ok(vol);
    }

    // Check MBR partition table entries at offset 446.
    if read_le_u16(&sector0, 510) == 0xAA55 {
        for i in 0..4 {
            let off = 446 + i * 16;
            let ptype = sector0[off + 4];
            if ptype == 0x0B || ptype == 0x0C || ptype == 0xEF {
                let lba = u64::from(read_le_u32(&sector0, off + 8));
                if lba > 0 {
                    let mut bpb_sec = [0u8; SECTOR_SIZE];
                    virtio_blk::read_sectors(lba, &mut bpb_sec)?;
                    if let Some(vol) = parse_bpb(&bpb_sec, lba) {
                        *ROOT_VOLUME.lock_irqsave() = Some(vol);
                        return Ok(vol);
                    }
                }
            }
        }
    }

    Err(KernelError::NotFound)
}

impl Fat32Volume {
    fn cluster_to_lba(&self, cluster: u32) -> u64 {
        self.data_start_lba + u64::from(cluster - 2) * u64::from(self.sectors_per_cluster)
    }

    fn cluster_size_bytes(&self) -> usize {
        usize::from(self.sectors_per_cluster) * SECTOR_SIZE
    }

    fn read_cluster(&self, cluster: u32, buf: &mut [u8]) -> Result<(), KernelError> {
        if cluster < 2 || buf.len() != self.cluster_size_bytes() {
            return Err(KernelError::InvalidArgument);
        }
        virtio_blk::read_sectors(self.cluster_to_lba(cluster), buf)
    }

    fn write_cluster(&self, cluster: u32, buf: &[u8]) -> Result<(), KernelError> {
        if cluster < 2 || buf.len() != self.cluster_size_bytes() {
            return Err(KernelError::InvalidArgument);
        }
        virtio_blk::write_sectors(self.cluster_to_lba(cluster), buf)
    }

    fn set_fat_entry(&self, cluster: u32, value: u32) -> Result<(), KernelError> {
        if cluster < 2 {
            return Err(KernelError::InvalidArgument);
        }
        let fat_offset = u64::from(cluster) * 4;
        let sector_rel = fat_offset / SECTOR_SIZE as u64;
        let entry_off = (fat_offset % SECTOR_SIZE as u64) as usize;
        if sector_rel >= u64::from(self.fat_size_sectors) {
            return Err(KernelError::OutOfMemory);
        }

        let mut sec = [0u8; SECTOR_SIZE];
        let first_fat_lba = self.fat_start_lba + sector_rel;
        virtio_blk::read_sectors(first_fat_lba, &mut sec)?;
        let old = read_le_u32(&sec, entry_off);
        let new_val = (old & 0xF000_0000) | (value & 0x0FFF_FFFF);
        write_le_u32(&mut sec, entry_off, new_val);

        for fat_idx in 0..u64::from(self.num_fats) {
            let lba = self.fat_start_lba + fat_idx * u64::from(self.fat_size_sectors) + sector_rel;
            virtio_blk::write_sectors(lba, &sec)?;
        }
        Ok(())
    }

    fn alloc_cluster(&self) -> Result<u32, KernelError> {
        let max_cluster = self.total_clusters.saturating_add(2);
        let mut sec = [0u8; SECTOR_SIZE];
        let entries_per_sector = SECTOR_SIZE / 4;

        for sector_rel in 0..u64::from(self.fat_size_sectors) {
            let lba = self.fat_start_lba + sector_rel;
            virtio_blk::read_sectors(lba, &mut sec)?;
            for i in 0..entries_per_sector {
                let cluster = (sector_rel as u32) * (entries_per_sector as u32) + (i as u32);
                if cluster < 2 {
                    continue;
                }
                if cluster >= max_cluster {
                    return Err(KernelError::OutOfMemory);
                }
                let val = read_le_u32(&sec, i * 4) & 0x0FFF_FFFF;
                if val == 0 {
                    self.set_fat_entry(cluster, FAT32_EOC_MARK)?;
                    let zeros = vec![0u8; self.cluster_size_bytes()];
                    self.write_cluster(cluster, &zeros)?;
                    return Ok(cluster);
                }
            }
        }
        Err(KernelError::OutOfMemory)
    }

    fn free_chain(&self, start_cluster: u32) -> Result<(), KernelError> {
        let mut cur = start_cluster;
        for _ in 0..65536 {
            if cur < 2 {
                break;
            }
            let next = self.next_cluster(cur)?;
            self.set_fat_entry(cur, 0)?;
            match next {
                Some(n) => cur = n,
                None => break,
            }
        }
        Ok(())
    }

    fn next_cluster(&self, cluster: u32) -> Result<Option<u32>, KernelError> {
        let fat_offset = u64::from(cluster) * 4;
        let fat_sector = self.fat_start_lba + (fat_offset / SECTOR_SIZE as u64);
        let entry_off = (fat_offset % SECTOR_SIZE as u64) as usize;

        let mut sec = [0u8; SECTOR_SIZE];
        virtio_blk::read_sectors(fat_sector, &mut sec)?;
        let val = read_le_u32(&sec, entry_off) & 0x0FFF_FFFF;

        if val >= FAT32_EOC || val < 2 {
            Ok(None)
        } else {
            Ok(Some(val))
        }
    }

    fn find_in_dir(&self, dir_cluster: u32, target: &str) -> Result<DirEntry, KernelError> {
        let mut cluster = dir_cluster;
        let mut buf = vec![0u8; self.cluster_size_bytes()];
        let mut lfn_parts: Vec<String> = Vec::new();

        for _ in 0..1024 {
            self.read_cluster(cluster, &mut buf)?;

            for (idx, chunk) in buf.chunks_exact(32).enumerate() {
                let first = chunk[0];
                if first == 0x00 {
                    return Err(KernelError::NotFound);
                }
                if first == 0xE5 {
                    lfn_parts.clear();
                    continue;
                }

                let attr = chunk[11];
                if attr == ATTR_LFN {
                    let mut part = String::new();
                    let offsets = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
                    for &o in &offsets {
                        let ch = read_le_u16(chunk, o);
                        if ch == 0x0000 || ch == 0xFFFF {
                            break;
                        }
                        if ch < 0x80 {
                            part.push(ch as u8 as char);
                        }
                    }
                    lfn_parts.push(part);
                    continue;
                }

                // Skip volume labels.
                if (attr & 0x08) != 0 {
                    lfn_parts.clear();
                    continue;
                }

                // Reconstruct LFN (stored in reverse order) if present.
                let lfn_name = if !lfn_parts.is_empty() {
                    let mut full = String::new();
                    for p in lfn_parts.iter().rev() {
                        full.push_str(p);
                    }
                    lfn_parts.clear();
                    Some(full)
                } else {
                    None
                };

                let short_name = decode_short_name(&chunk[0..11]);
                let matched = lfn_name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(target))
                    || short_name.eq_ignore_ascii_case(target);

                if matched {
                    let hi = u32::from(read_le_u16(chunk, 20));
                    let lo = u32::from(read_le_u16(chunk, 26));
                    let first_cluster = (hi << 16) | lo;
                    let size = read_le_u32(chunk, 28);
                    return Ok(DirEntry {
                        first_cluster,
                        size,
                        is_dir: (attr & ATTR_DIRECTORY) != 0,
                        entry_cluster: cluster,
                        entry_offset: idx * 32,
                    });
                }
            }

            match self.next_cluster(cluster)? {
                Some(next) => cluster = next,
                None => break,
            }
        }

        Err(KernelError::NotFound)
    }

    pub fn read_file(&self, path: &str) -> Result<Vec<u8>, KernelError> {
        let mut cur_cluster = self.root_cluster;
        let mut entry: Option<DirEntry> = None;

        for component in path.split('/').filter(|s| !s.is_empty()) {
            if let Some(prev) = entry {
                if !prev.is_dir {
                    return Err(KernelError::NotFound);
                }
                cur_cluster = prev.first_cluster;
            }
            let found = self.find_in_dir(cur_cluster, component)?;
            entry = Some(found);
        }

        let file = entry.ok_or(KernelError::NotFound)?;
        if file.is_dir {
            return Err(KernelError::InvalidArgument);
        }

        let total_size = file.size as usize;
        if total_size == 0 {
            return Ok(Vec::new());
        }

        let mut out = Vec::with_capacity(total_size);
        let mut cluster = file.first_cluster;
        let mut buf = vec![0u8; self.cluster_size_bytes()];

        while out.len() < total_size {
            self.read_cluster(cluster, &mut buf)?;
            let remaining = total_size - out.len();
            let to_copy = remaining.min(buf.len());
            out.extend_from_slice(&buf[..to_copy]);

            if out.len() >= total_size {
                break;
            }
            match self.next_cluster(cluster)? {
                Some(next) => cluster = next,
                None => break,
            }
        }

        Ok(out)
    }

    pub fn list_dir(&self, path: &str) -> Result<Vec<(String, bool)>, KernelError> {
        let mut dir_cluster = self.root_cluster;
        for component in path.split('/').filter(|s| !s.is_empty()) {
            let found = self.find_in_dir(dir_cluster, component)?;
            if !found.is_dir {
                return Err(KernelError::InvalidArgument);
            }
            dir_cluster = found.first_cluster;
        }

        let mut results: Vec<(String, bool)> = Vec::new();
        let mut cluster = dir_cluster;
        let mut buf = vec![0u8; self.cluster_size_bytes()];
        let mut lfn_parts: Vec<String> = Vec::new();

        for _ in 0..1024 {
            self.read_cluster(cluster, &mut buf)?;

            for chunk in buf.chunks_exact(32) {
                let first = chunk[0];
                if first == 0x00 {
                    return Ok(results);
                }
                if first == 0xE5 {
                    lfn_parts.clear();
                    continue;
                }

                let attr = chunk[11];
                if attr == ATTR_LFN {
                    let mut part = String::new();
                    let offsets = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
                    for &o in &offsets {
                        let ch = read_le_u16(chunk, o);
                        if ch == 0x0000 || ch == 0xFFFF {
                            break;
                        }
                        if ch < 0x80 {
                            part.push(ch as u8 as char);
                        }
                    }
                    lfn_parts.push(part);
                    continue;
                }

                if (attr & 0x08) != 0 {
                    lfn_parts.clear();
                    continue;
                }

                let name = if !lfn_parts.is_empty() {
                    let mut full = String::new();
                    for p in lfn_parts.iter().rev() {
                        full.push_str(p);
                    }
                    lfn_parts.clear();
                    full
                } else {
                    decode_short_name(&chunk[0..11])
                };

                if name != "." && name != ".." {
                    results.push((name, (attr & ATTR_DIRECTORY) != 0));
                }
            }

            match self.next_cluster(cluster)? {
                Some(next) => cluster = next,
                None => break,
            }
        }

        Ok(results)
    }

    fn resolve_dir(&self, path: &str) -> Result<u32, KernelError> {
        let mut dir_cluster = self.root_cluster;
        for component in path.split('/').filter(|s| !s.is_empty() && *s != ".") {
            let found = self.find_in_dir(dir_cluster, component)?;
            if !found.is_dir {
                return Err(KernelError::InvalidArgument);
            }
            dir_cluster = found.first_cluster;
        }
        Ok(dir_cluster)
    }

    fn write_data_chain(&self, data: &[u8]) -> Result<u32, KernelError> {
        if data.is_empty() {
            return Ok(0);
        }
        let csize = self.cluster_size_bytes();
        let num_clusters = data.len().div_ceil(csize);
        let mut first = 0u32;
        let mut prev = 0u32;
        let mut buf = vec![0u8; csize];

        for i in 0..num_clusters {
            let c = self.alloc_cluster()?;
            if first == 0 {
                first = c;
            } else {
                self.set_fat_entry(prev, c)?;
            }
            prev = c;

            buf.fill(0);
            let start = i * csize;
            let end = (start + csize).min(data.len());
            buf[..(end - start)].copy_from_slice(&data[start..end]);
            self.write_cluster(c, &buf)?;
        }
        Ok(first)
    }

    fn insert_dir_entry(
        &self,
        dir_cluster: u32,
        short_name: &[u8; 11],
        attr: u8,
        first_cluster: u32,
        size: u32,
    ) -> Result<(), KernelError> {
        let mut entry = [0u8; 32];
        entry[0..11].copy_from_slice(short_name);
        entry[11] = attr;
        write_le_u16(&mut entry, 20, ((first_cluster >> 16) & 0xFFFF) as u16);
        write_le_u16(&mut entry, 26, (first_cluster & 0xFFFF) as u16);
        write_le_u32(&mut entry, 28, size);

        let csize = self.cluster_size_bytes();
        let mut buf = vec![0u8; csize];
        let mut cluster = dir_cluster;

        for _ in 0..1024 {
            self.read_cluster(cluster, &mut buf)?;
            for off in (0..csize).step_by(32) {
                let first = buf[off];
                if first == 0x00 || first == 0xE5 {
                    buf[off..off + 32].copy_from_slice(&entry);
                    self.write_cluster(cluster, &buf)?;
                    return Ok(());
                }
            }
            match self.next_cluster(cluster)? {
                Some(next) => cluster = next,
                None => {
                    let new_c = self.alloc_cluster()?;
                    self.set_fat_entry(cluster, new_c)?;
                    buf.fill(0);
                    buf[0..32].copy_from_slice(&entry);
                    self.write_cluster(new_c, &buf)?;
                    return Ok(());
                }
            }
        }
        Err(KernelError::OutOfMemory)
    }

    pub fn write_file(&self, path: &str, data: &[u8]) -> Result<(), KernelError> {
        let (parent, leaf) = split_parent_leaf(path)?;
        let dir_cluster = self.resolve_dir(parent)?;
        let size_u32 = u32::try_from(data.len()).map_err(|_| KernelError::OutOfMemory)?;

        match self.find_in_dir(dir_cluster, leaf) {
            Ok(existing) => {
                if existing.is_dir {
                    return Err(KernelError::InvalidArgument);
                }
                if existing.first_cluster >= 2 {
                    self.free_chain(existing.first_cluster)?;
                }
                let new_first = self.write_data_chain(data)?;
                let mut buf = vec![0u8; self.cluster_size_bytes()];
                self.read_cluster(existing.entry_cluster, &mut buf)?;
                let off = existing.entry_offset;
                write_le_u16(&mut buf, off + 20, ((new_first >> 16) & 0xFFFF) as u16);
                write_le_u16(&mut buf, off + 26, (new_first & 0xFFFF) as u16);
                write_le_u32(&mut buf, off + 28, size_u32);
                self.write_cluster(existing.entry_cluster, &buf)?;
                Ok(())
            }
            Err(KernelError::NotFound) => {
                let short = encode_short_name(leaf)?;
                let first_cluster = self.write_data_chain(data)?;
                self.insert_dir_entry(dir_cluster, &short, ATTR_ARCHIVE, first_cluster, size_u32)
            }
            Err(e) => Err(e),
        }
    }

    pub fn create_dir(&self, path: &str) -> Result<(), KernelError> {
        let (parent, leaf) = split_parent_leaf(path)?;
        let parent_cluster = self.resolve_dir(parent)?;
        if self.find_in_dir(parent_cluster, leaf).is_ok() {
            return Err(KernelError::AlreadyExists);
        }
        let short = encode_short_name(leaf)?;
        let new_cluster = self.alloc_cluster()?;

        // Initialize mandatory '.' and '..' entries in the new directory cluster.
        let mut dir_buf = vec![0u8; self.cluster_size_bytes()];
        let dot: [u8; 11] = *b".          ";
        let dotdot: [u8; 11] = *b"..         ";
        dir_buf[0..11].copy_from_slice(&dot);
        dir_buf[11] = ATTR_DIRECTORY;
        write_le_u16(&mut dir_buf, 20, ((new_cluster >> 16) & 0xFFFF) as u16);
        write_le_u16(&mut dir_buf, 26, (new_cluster & 0xFFFF) as u16);

        let parent_ref = if parent_cluster == self.root_cluster {
            0
        } else {
            parent_cluster
        };
        dir_buf[32..43].copy_from_slice(&dotdot);
        dir_buf[43] = ATTR_DIRECTORY;
        write_le_u16(&mut dir_buf, 52, ((parent_ref >> 16) & 0xFFFF) as u16);
        write_le_u16(&mut dir_buf, 58, (parent_ref & 0xFFFF) as u16);
        self.write_cluster(new_cluster, &dir_buf)?;

        self.insert_dir_entry(parent_cluster, &short, ATTR_DIRECTORY, new_cluster, 0)
    }

    pub fn remove_entry(&self, path: &str) -> Result<(), KernelError> {
        let (parent, leaf) = split_parent_leaf(path)?;
        let parent_cluster = self.resolve_dir(parent)?;
        let found = self.find_in_dir(parent_cluster, leaf)?;

        if found.is_dir {
            let children = self.list_dir(path)?;
            if !children.is_empty() {
                return Err(KernelError::Busy);
            }
        }

        // Mark 8.3 entry (and immediately preceding LFN entries in the same cluster) deleted.
        let mut buf = vec![0u8; self.cluster_size_bytes()];
        self.read_cluster(found.entry_cluster, &mut buf)?;
        buf[found.entry_offset] = 0xE5;
        let mut back = found.entry_offset;
        while back >= 32 {
            back -= 32;
            if buf[back + 11] == ATTR_LFN && buf[back] != 0xE5 {
                buf[back] = 0xE5;
            } else {
                break;
            }
        }
        self.write_cluster(found.entry_cluster, &buf)?;

        if found.first_cluster >= 2 {
            self.free_chain(found.first_cluster)?;
        }
        Ok(())
    }
}

fn split_parent_leaf(path: &str) -> Result<(&str, &str), KernelError> {
    let trimmed = path.trim_matches('/');
    if trimmed.is_empty() {
        return Err(KernelError::InvalidArgument);
    }
    match trimmed.rfind('/') {
        Some(idx) => {
            let parent = &trimmed[..idx];
            let leaf = &trimmed[idx + 1..];
            if leaf.is_empty() || leaf == "." || leaf == ".." {
                return Err(KernelError::InvalidArgument);
            }
            Ok((parent, leaf))
        }
        None => {
            if trimmed == "." || trimmed == ".." {
                return Err(KernelError::InvalidArgument);
            }
            Ok(("", trimmed))
        }
    }
}

fn encode_short_name(name: &str) -> Result<[u8; 11], KernelError> {
    if name.is_empty() || name.starts_with('.') {
        return Err(KernelError::InvalidArgument);
    }
    let mut out = [b' '; 11];
    let (base, ext) = match name.rfind('.') {
        Some(dot) => (&name[..dot], &name[dot + 1..]),
        None => (name, ""),
    };
    if base.is_empty() || base.len() > 8 || ext.len() > 3 {
        return Err(KernelError::InvalidArgument);
    }
    for (i, b) in base.bytes().enumerate() {
        out[i] = sanitize_short_char(b)?;
    }
    for (i, b) in ext.bytes().enumerate() {
        out[8 + i] = sanitize_short_char(b)?;
    }
    Ok(out)
}

fn sanitize_short_char(b: u8) -> Result<u8, KernelError> {
    match b {
        b'a'..=b'z' => Ok(b - b'a' + b'A'),
        b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'-' | b'~' | b'!' | b'#' | b'$' => Ok(b),
        _ => Err(KernelError::InvalidArgument),
    }
}

fn decode_short_name(raw: &[u8]) -> String {
    let base = core::str::from_utf8(&raw[0..8]).unwrap_or("").trim_end();
    let ext = core::str::from_utf8(&raw[8..11]).unwrap_or("").trim_end();
    let mut out = String::new();
    out.push_str(base);
    if !ext.is_empty() {
        out.push('.');
        out.push_str(ext);
    }
    out
}

/// Reads a file from the mounted root FAT32 volume by absolute path.
pub fn read_file(path: &str) -> Result<Vec<u8>, KernelError> {
    let guard = ROOT_VOLUME.lock_irqsave();
    let vol = guard.as_ref().ok_or(KernelError::NotFound)?;
    vol.read_file(path)
}

/// Lists entries `(name, is_dir)` in a directory on the mounted root FAT32 volume.
pub fn list_dir(path: &str) -> Result<Vec<(String, bool)>, KernelError> {
    let guard = ROOT_VOLUME.lock_irqsave();
    let vol = guard.as_ref().ok_or(KernelError::NotFound)?;
    vol.list_dir(path)
}

/// Creates or overwrites a file on the mounted root FAT32 volume (persisted to VirtIO-blk).
pub fn write_file(path: &str, data: &[u8]) -> Result<(), KernelError> {
    let guard = ROOT_VOLUME.lock_irqsave();
    let vol = guard.as_ref().ok_or(KernelError::NotFound)?;
    vol.write_file(path, data)
}

/// Creates a new directory on the mounted root FAT32 volume.
pub fn create_dir(path: &str) -> Result<(), KernelError> {
    let guard = ROOT_VOLUME.lock_irqsave();
    let vol = guard.as_ref().ok_or(KernelError::NotFound)?;
    vol.create_dir(path)
}

/// Deletes a file or empty directory on the mounted root FAT32 volume.
pub fn remove_entry(path: &str) -> Result<(), KernelError> {
    let guard = ROOT_VOLUME.lock_irqsave();
    let vol = guard.as_ref().ok_or(KernelError::NotFound)?;
    vol.remove_entry(path)
}

/// Returns `true` if the parent directory of `path` exists on the FAT32 volume.
pub fn parent_dir_exists(path: &str) -> bool {
    let Ok((parent, _)) = split_parent_leaf(path) else {
        return false;
    };
    let guard = ROOT_VOLUME.lock_irqsave();
    let Some(vol) = guard.as_ref() else {
        return false;
    };
    vol.resolve_dir(parent).is_ok()
}
