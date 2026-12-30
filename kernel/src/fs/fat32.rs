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

const LFN_CHAR_OFFSETS: [usize; 13] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];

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
    pub fsinfo_sector: u16,
    pub fat_start_lba: u64,
    pub data_start_lba: u64,
    pub total_clusters: u32,
}

#[derive(Debug, Clone, Copy)]
struct DirEntry {
    first_cluster: u32,
    size: u32,
    attr: u8,
    is_dir: bool,
    /// First 32-byte slot index in the flattened directory table (first LFN slot if LFN exists, else `short_slot`).
    first_slot: usize,
    /// 32-byte slot index of the 8.3 directory entry in the flattened directory table.
    short_slot: usize,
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

/// Computes the standard VFAT 8.3 alias checksum (`linux/fs/fat/fat.h:fat_checksum`).
pub fn fat_checksum(short_name: &[u8; 11]) -> u8 {
    let mut sum = 0u8;
    for &b in short_name {
        sum = sum.rotate_right(1).wrapping_add(b);
    }
    sum
}

/// Self-checks VFAT `fat_checksum` against Linux KUnit vectors and LFN slot layout at boot.
pub fn verify_lfn_invariants() -> Result<(), &'static str> {
    if fat_checksum(b"VMLINUX    ") != 44
        || fat_checksum(b"README  TXT") != 115
        || fat_checksum(b"ABCDEFGHA  ") != 98
    {
        return Err("fat_checksum KUnit vector mismatch");
    }
    let slots = build_dir_entry_slots("config.json.tmp", &[], ATTR_ARCHIVE, 42, 19)
        .map_err(|_| "build_dir_entry_slots failed")?;
    // "config.json.tmp" = 15 chars -> ceil(15/13) = 2 LFN slots + 1 short 8.3 slot = 3 slots.
    if slots.len() != 3 || slots[0][0] != (0x40 | 2) || slots[1][0] != 1 {
        return Err("LFN slot count or sequence header mismatch");
    }
    if slots[0][11] != ATTR_LFN || slots[1][11] != ATTR_LFN {
        return Err("LFN attribute mismatch");
    }
    let mut short_arr = [0u8; 11];
    short_arr.copy_from_slice(&slots[2][0..11]);
    let cksum = fat_checksum(&short_arr);
    if slots[0][13] != cksum || slots[1][13] != cksum {
        return Err("LFN alias checksum mismatch");
    }
    Ok(())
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
    let fsinfo_sector = read_le_u16(sector, 48);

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
        fsinfo_sector,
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
        let old_low = old & 0x0FFF_FFFF;
        let new_low = value & 0x0FFF_FFFF;
        let new_val = (old & 0xF000_0000) | new_low;
        write_le_u32(&mut sec, entry_off, new_val);

        for fat_idx in 0..u64::from(self.num_fats) {
            let lba = self.fat_start_lba + fat_idx * u64::from(self.fat_size_sectors) + sector_rel;
            virtio_blk::write_sectors(lba, &sec)?;
        }

        if (old_low == 0) != (new_low == 0)
            && self.fsinfo_sector > 0
            && self.fsinfo_sector < self.reserved_sectors
        {
            let fsi_lba = self.part_lba + u64::from(self.fsinfo_sector);
            let mut fsi = [0u8; SECTOR_SIZE];
            if virtio_blk::read_sectors(fsi_lba, &mut fsi).is_ok()
                && read_le_u32(&fsi, 0) == 0x4161_5252
                && read_le_u32(&fsi, 484) == 0x6141_7272
                && read_le_u16(&fsi, 510) == 0xAA55
            {
                let free_cnt = read_le_u32(&fsi, 488);
                if free_cnt != 0xFFFF_FFFF {
                    let next_free_cnt = if old_low == 0 {
                        free_cnt.saturating_sub(1)
                    } else {
                        free_cnt.saturating_add(1)
                    };
                    write_le_u32(&mut fsi, 488, next_free_cnt);
                    if old_low == 0 {
                        write_le_u32(&mut fsi, 492, cluster);
                    }
                    let _ = virtio_blk::write_sectors(fsi_lba, &fsi);
                }
            }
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

    fn read_dir_table(&self, dir_cluster: u32) -> Result<(Vec<u32>, Vec<u8>), KernelError> {
        let csize = self.cluster_size_bytes();
        let mut clusters: Vec<u32> = Vec::new();
        let mut table: Vec<u8> = Vec::new();
        let mut cur = dir_cluster;
        let mut buf = vec![0u8; csize];

        for _ in 0..1024 {
            self.read_cluster(cur, &mut buf)?;
            clusters.push(cur);
            table.extend_from_slice(&buf);
            match self.next_cluster(cur)? {
                Some(next) => cur = next,
                None => break,
            }
        }
        Ok((clusters, table))
    }

    fn flush_dir_slots(
        &self,
        clusters: &[u32],
        table: &[u8],
        start_slot: usize,
        end_slot_inclusive: usize,
    ) -> Result<(), KernelError> {
        let csize = self.cluster_size_bytes();
        let slots_per_cluster = csize / 32;
        if slots_per_cluster == 0 {
            return Err(KernelError::InvalidArgument);
        }
        let first_c_idx = start_slot / slots_per_cluster;
        let last_c_idx = end_slot_inclusive / slots_per_cluster;
        for c_idx in first_c_idx..=last_c_idx {
            let Some(&cluster) = clusters.get(c_idx) else {
                return Err(KernelError::InvalidArgument);
            };
            let byte_off = c_idx * csize;
            self.write_cluster(cluster, &table[byte_off..byte_off + csize])?;
        }
        Ok(())
    }

    fn find_in_table(table: &[u8], target: &str) -> Result<DirEntry, KernelError> {
        let mut lfn_parts: Vec<String> = Vec::new();
        let mut lfn_start_slot: Option<usize> = None;
        let mut lfn_cksum: Option<u8> = None;

        for (slot_idx, chunk) in table.chunks_exact(32).enumerate() {
            let first = chunk[0];
            if first == 0x00 {
                return Err(KernelError::NotFound);
            }
            if first == 0xE5 {
                lfn_parts.clear();
                lfn_start_slot = None;
                lfn_cksum = None;
                continue;
            }

            let attr = chunk[11];
            if attr == ATTR_LFN {
                if (first & 0x40) != 0 || lfn_start_slot.is_none() {
                    lfn_parts.clear();
                    lfn_start_slot = Some(slot_idx);
                    lfn_cksum = Some(chunk[13]);
                } else if lfn_cksum != Some(chunk[13]) {
                    lfn_parts.clear();
                    lfn_start_slot = None;
                    lfn_cksum = None;
                    continue;
                }
                let mut part = String::new();
                for &o in &LFN_CHAR_OFFSETS {
                    let ch = read_le_u16(chunk, o);
                    if ch == 0x0000 || ch == 0xFFFF {
                        break;
                    }
                    if let Some(c) = char::from_u32(u32::from(ch)) {
                        part.push(c);
                    }
                }
                lfn_parts.push(part);
                continue;
            }

            if (attr & 0x08) != 0 {
                lfn_parts.clear();
                lfn_start_slot = None;
                lfn_cksum = None;
                continue;
            }

            let mut short_arr = [0u8; 11];
            short_arr.copy_from_slice(&chunk[0..11]);
            let valid_lfn =
                !lfn_parts.is_empty() && lfn_cksum == Some(fat_checksum(&short_arr));
            let first_slot = if valid_lfn {
                lfn_start_slot.unwrap_or(slot_idx)
            } else {
                slot_idx
            };

            let lfn_name = if valid_lfn {
                let mut full = String::new();
                for p in lfn_parts.iter().rev() {
                    full.push_str(p);
                }
                Some(full)
            } else {
                None
            };
            lfn_parts.clear();
            lfn_start_slot = None;
            lfn_cksum = None;

            let short_name = decode_short_name(&short_arr, chunk[12]);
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
                    attr,
                    is_dir: (attr & ATTR_DIRECTORY) != 0,
                    first_slot,
                    short_slot: slot_idx,
                });
            }
        }

        Err(KernelError::NotFound)
    }

    fn find_in_dir(&self, dir_cluster: u32, target: &str) -> Result<DirEntry, KernelError> {
        let (_clusters, table) = self.read_dir_table(dir_cluster)?;
        Self::find_in_table(&table, target)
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
        let dir_cluster = self.resolve_dir(path)?;
        let (_clusters, table) = self.read_dir_table(dir_cluster)?;

        let mut results: Vec<(String, bool)> = Vec::new();
        let mut lfn_parts: Vec<String> = Vec::new();
        let mut lfn_cksum: Option<u8> = None;

        for chunk in table.chunks_exact(32) {
            let first = chunk[0];
            if first == 0x00 {
                break;
            }
            if first == 0xE5 {
                lfn_parts.clear();
                lfn_cksum = None;
                continue;
            }

            let attr = chunk[11];
            if attr == ATTR_LFN {
                if (first & 0x40) != 0 || lfn_cksum.is_none() {
                    lfn_parts.clear();
                    lfn_cksum = Some(chunk[13]);
                } else if lfn_cksum != Some(chunk[13]) {
                    lfn_parts.clear();
                    lfn_cksum = None;
                    continue;
                }
                let mut part = String::new();
                for &o in &LFN_CHAR_OFFSETS {
                    let ch = read_le_u16(chunk, o);
                    if ch == 0x0000 || ch == 0xFFFF {
                        break;
                    }
                    if let Some(c) = char::from_u32(u32::from(ch)) {
                        part.push(c);
                    }
                }
                lfn_parts.push(part);
                continue;
            }

            if (attr & 0x08) != 0 {
                lfn_parts.clear();
                lfn_cksum = None;
                continue;
            }

            let mut short_arr = [0u8; 11];
            short_arr.copy_from_slice(&chunk[0..11]);
            let valid_lfn =
                !lfn_parts.is_empty() && lfn_cksum == Some(fat_checksum(&short_arr));
            let name = if valid_lfn {
                let mut full = String::new();
                for p in lfn_parts.iter().rev() {
                    full.push_str(p);
                }
                full
            } else {
                decode_short_name(&short_arr, chunk[12])
            };
            lfn_parts.clear();
            lfn_cksum = None;

            if name != "." && name != ".." {
                results.push((name, (attr & ATTR_DIRECTORY) != 0));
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

    fn insert_named_entry(
        &self,
        dir_cluster: u32,
        leaf_name: &str,
        attr: u8,
        first_cluster: u32,
        size: u32,
    ) -> Result<(), KernelError> {
        let csize = self.cluster_size_bytes();
        let (mut clusters, mut table) = self.read_dir_table(dir_cluster)?;
        let slots = build_dir_entry_slots(leaf_name, &table, attr, first_cluster, size)?;
        let needed = slots.len();

        let start_slot = loop {
            if let Some(pos) = find_contiguous_free_slots(&table, needed) {
                break pos;
            }
            let last_cluster = *clusters.last().ok_or(KernelError::InvalidArgument)?;
            let new_c = self.alloc_cluster()?;
            self.set_fat_entry(last_cluster, new_c)?;
            clusters.push(new_c);
            table.resize(table.len() + csize, 0);
        };

        for (i, slot) in slots.iter().enumerate() {
            let off = (start_slot + i) * 32;
            table[off..off + 32].copy_from_slice(slot);
        }

        self.flush_dir_slots(&clusters, &table, start_slot, start_slot + needed - 1)
    }

    pub fn write_file(&self, path: &str, data: &[u8]) -> Result<(), KernelError> {
        let (parent, leaf) = split_parent_leaf(path)?;
        let dir_cluster = self.resolve_dir(parent)?;
        let size_u32 = u32::try_from(data.len()).map_err(|_| KernelError::OutOfMemory)?;
        let (clusters, mut table) = self.read_dir_table(dir_cluster)?;

        match Self::find_in_table(&table, leaf) {
            Ok(existing) => {
                if existing.is_dir {
                    return Err(KernelError::InvalidArgument);
                }
                if existing.first_cluster >= 2 {
                    self.free_chain(existing.first_cluster)?;
                }
                let new_first = self.write_data_chain(data)?;
                let off = existing.short_slot * 32;
                write_le_u16(&mut table, off + 20, ((new_first >> 16) & 0xFFFF) as u16);
                write_le_u16(&mut table, off + 26, (new_first & 0xFFFF) as u16);
                write_le_u32(&mut table, off + 28, size_u32);
                if let Err(e) =
                    self.flush_dir_slots(&clusters, &table, existing.short_slot, existing.short_slot)
                {
                    if new_first >= 2 {
                        let _ = self.free_chain(new_first);
                    }
                    return Err(e);
                }
                Ok(())
            }
            Err(KernelError::NotFound) => {
                let first_cluster = self.write_data_chain(data)?;
                if let Err(e) = self.insert_named_entry(
                    dir_cluster,
                    leaf,
                    ATTR_ARCHIVE,
                    first_cluster,
                    size_u32,
                ) {
                    if first_cluster >= 2 {
                        let _ = self.free_chain(first_cluster);
                    }
                    return Err(e);
                }
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    pub fn truncate_file(&self, path: &str, new_len: u64) -> Result<(), KernelError> {
        let target_len = usize::try_from(new_len).map_err(|_| KernelError::OutOfMemory)?;
        let _ = u32::try_from(target_len).map_err(|_| KernelError::OutOfMemory)?;
        let mut data = self.read_file(path)?;
        data.resize(target_len, 0);
        self.write_file(path, &data)
    }

    pub fn create_dir(&self, path: &str) -> Result<(), KernelError> {
        let (parent, leaf) = split_parent_leaf(path)?;
        let parent_cluster = self.resolve_dir(parent)?;
        if self.find_in_dir(parent_cluster, leaf).is_ok() {
            return Err(KernelError::AlreadyExists);
        }
        validate_vfat_name(leaf)?;
        let new_cluster = self.alloc_cluster()?;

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

        self.insert_named_entry(parent_cluster, leaf, ATTR_DIRECTORY, new_cluster, 0)
    }

    pub fn remove_entry(&self, path: &str) -> Result<(), KernelError> {
        let (parent, leaf) = split_parent_leaf(path)?;
        let parent_cluster = self.resolve_dir(parent)?;
        let (clusters, mut table) = self.read_dir_table(parent_cluster)?;
        let found = Self::find_in_table(&table, leaf)?;

        if found.is_dir {
            let children = self.list_dir(path)?;
            if !children.is_empty() {
                return Err(KernelError::Busy);
            }
        }

        for s in found.first_slot..=found.short_slot {
            table[s * 32] = 0xE5;
        }
        self.flush_dir_slots(&clusters, &table, found.first_slot, found.short_slot)?;

        if found.first_cluster >= 2 {
            self.free_chain(found.first_cluster)?;
        }
        Ok(())
    }

    pub fn rename_entry(
        &self,
        old_path: &str,
        new_path: &str,
        replace_existing: bool,
    ) -> Result<(), KernelError> {
        let (old_parent, old_leaf) = split_parent_leaf(old_path)?;
        let (new_parent, new_leaf) = split_parent_leaf(new_path)?;
        validate_vfat_name(new_leaf)?;

        let old_p_cluster = self.resolve_dir(old_parent)?;
        let new_p_cluster = self.resolve_dir(new_parent)?;

        let (_old_clusters_initial, old_table_initial) = self.read_dir_table(old_p_cluster)?;
        let old_entry = Self::find_in_table(&old_table_initial, old_leaf)?;

        let (_new_clusters_check, new_table_check) = self.read_dir_table(new_p_cluster)?;
        if let Ok(dst_entry) = Self::find_in_table(&new_table_check, new_leaf) {
            let same_physical_entry =
                old_p_cluster == new_p_cluster && dst_entry.short_slot == old_entry.short_slot;
            if same_physical_entry {
                if old_leaf == new_leaf {
                    return Ok(());
                }
                // Case-only rename in the same directory: delete old slots (preserving clusters) and insert new casing.
                let (clusters, mut table) = self.read_dir_table(old_p_cluster)?;
                for s in old_entry.first_slot..=old_entry.short_slot {
                    table[s * 32] = 0xE5;
                }
                self.flush_dir_slots(&clusters, &table, old_entry.first_slot, old_entry.short_slot)?;
                return self.insert_named_entry(
                    new_p_cluster,
                    new_leaf,
                    old_entry.attr,
                    old_entry.first_cluster,
                    old_entry.size,
                );
            }
            if !replace_existing {
                return Err(KernelError::AlreadyExists);
            }
            if old_entry.is_dir != dst_entry.is_dir {
                return Err(KernelError::InvalidArgument);
            }
            self.remove_entry(new_path)?;
        }

        // Insert new directory entry referencing the exact same `first_cluster` and `size` (O(1) data-preserving move).
        self.insert_named_entry(
            new_p_cluster,
            new_leaf,
            old_entry.attr,
            old_entry.first_cluster,
            old_entry.size,
        )?;

        // Mark ONLY the old directory slots deleted (`0xE5`), without freeing `old_entry.first_cluster`.
        let (old_clusters, mut old_table) = self.read_dir_table(old_p_cluster)?;
        for s in old_entry.first_slot..=old_entry.short_slot {
            old_table[s * 32] = 0xE5;
        }
        self.flush_dir_slots(
            &old_clusters,
            &old_table,
            old_entry.first_slot,
            old_entry.short_slot,
        )?;

        // If a directory moved to a different parent directory, update its `..` entry.
        if old_entry.is_dir && old_p_cluster != new_p_cluster && old_entry.first_cluster >= 2 {
            let mut dir_buf = vec![0u8; self.cluster_size_bytes()];
            self.read_cluster(old_entry.first_cluster, &mut dir_buf)?;
            let parent_ref = if new_p_cluster == self.root_cluster {
                0
            } else {
                new_p_cluster
            };
            write_le_u16(&mut dir_buf, 52, ((parent_ref >> 16) & 0xFFFF) as u16);
            write_le_u16(&mut dir_buf, 58, (parent_ref & 0xFFFF) as u16);
            self.write_cluster(old_entry.first_cluster, &dir_buf)?;
        }

        Ok(())
    }
}

fn find_contiguous_free_slots(table: &[u8], needed: usize) -> Option<usize> {
    if needed == 0 {
        return Some(0);
    }
    let mut run_start = 0usize;
    let mut run_len = 0usize;
    for (idx, chunk) in table.chunks_exact(32).enumerate() {
        if chunk[0] == 0x00 || chunk[0] == 0xE5 {
            if run_len == 0 {
                run_start = idx;
            }
            run_len += 1;
            if run_len >= needed {
                return Some(run_start);
            }
        } else {
            run_len = 0;
        }
    }
    None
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

fn validate_vfat_name(name: &str) -> Result<(), KernelError> {
    if name.is_empty() || name == "." || name == ".." || name.ends_with(' ') || name.ends_with('.')
    {
        return Err(KernelError::InvalidArgument);
    }
    let mut count = 0usize;
    for c in name.chars() {
        count += 1;
        if count > 255 {
            return Err(KernelError::InvalidArgument);
        }
        let cp = c as u32;
        if cp < 0x20 || cp > 0xFFFF {
            return Err(KernelError::InvalidArgument);
        }
        if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            return Err(KernelError::InvalidArgument);
        }
    }
    Ok(())
}

fn is_valid_strict_83_byte(b: u8) -> bool {
    matches!(
        b,
        b'A'..=b'Z'
            | b'0'..=b'9'
            | b'_'
            | b'-'
            | b'~'
            | b'!'
            | b'#'
            | b'$'
            | b'%'
            | b'&'
            | b'\''
            | b'('
            | b')'
            | b'@'
            | b'^'
            | b'`'
            | b'{'
            | b'}'
    )
}

fn try_encode_strict_upper_83(name: &str) -> Option<[u8; 11]> {
    if name.is_empty() || name.starts_with('.') {
        return None;
    }
    let mut dot_count = 0usize;
    let mut dot_pos = None;
    for (i, b) in name.bytes().enumerate() {
        if b == b'.' {
            dot_count += 1;
            if dot_count > 1 {
                return None;
            }
            dot_pos = Some(i);
        } else if !is_valid_strict_83_byte(b) {
            return None;
        }
    }
    let (base, ext) = match dot_pos {
        Some(d) => (&name[..d], &name[d + 1..]),
        None => (name, ""),
    };
    if base.is_empty() || base.len() > 8 || ext.len() > 3 {
        return None;
    }
    let mut out = [b' '; 11];
    out[..base.len()].copy_from_slice(base.as_bytes());
    out[8..8 + ext.len()].copy_from_slice(ext.as_bytes());
    Some(out)
}

fn short_alias_exists_in_table(table: &[u8], candidate: &[u8; 11]) -> bool {
    for chunk in table.chunks_exact(32) {
        let first = chunk[0];
        if first == 0x00 {
            break;
        }
        if first == 0xE5 || chunk[11] == ATTR_LFN || (chunk[11] & 0x08) != 0 {
            continue;
        }
        if &chunk[0..11] == candidate {
            return true;
        }
    }
    false
}

fn sanitize_alias_char(c: char) -> Option<u8> {
    if c.is_ascii() {
        let b = (c as u8).to_ascii_uppercase();
        if is_valid_strict_83_byte(b) {
            return Some(b);
        }
        if b == b' ' || b == b'.' {
            return None;
        }
    }
    Some(b'_')
}

fn generate_unique_short_alias(name: &str, dir_table: &[u8]) -> Result<[u8; 11], KernelError> {
    let trimmed = name.trim_start_matches(['.', ' ']);
    let (raw_base, raw_ext) = match trimmed.rfind('.') {
        Some(dot) if dot > 0 => (&trimmed[..dot], &trimmed[dot + 1..]),
        _ => (trimmed, ""),
    };

    let mut base_clean: Vec<u8> = Vec::new();
    for c in raw_base.chars() {
        if let Some(b) = sanitize_alias_char(c) {
            base_clean.push(b);
            if base_clean.len() >= 8 {
                break;
            }
        }
    }
    if base_clean.is_empty() {
        base_clean.extend_from_slice(b"FILE");
    }

    let mut ext_clean: Vec<u8> = Vec::new();
    for c in raw_ext.chars() {
        if let Some(b) = sanitize_alias_char(c) {
            ext_clean.push(b);
            if ext_clean.len() >= 3 {
                break;
            }
        }
    }

    for tail in 1u32..=999 {
        let mut suffix = [0u8; 4];
        let suffix_len = if tail < 10 {
            suffix[0] = b'~';
            suffix[1] = b'0' + (tail as u8);
            2
        } else if tail < 100 {
            suffix[0] = b'~';
            suffix[1] = b'0' + ((tail / 10) as u8);
            suffix[2] = b'0' + ((tail % 10) as u8);
            3
        } else {
            suffix[0] = b'~';
            suffix[1] = b'0' + ((tail / 100) as u8);
            suffix[2] = b'0' + (((tail / 10) % 10) as u8);
            suffix[3] = b'0' + ((tail % 10) as u8);
            4
        };

        let prefix_len = base_clean.len().min(8 - suffix_len);
        let mut candidate = [b' '; 11];
        candidate[..prefix_len].copy_from_slice(&base_clean[..prefix_len]);
        candidate[prefix_len..prefix_len + suffix_len].copy_from_slice(&suffix[..suffix_len]);
        candidate[8..8 + ext_clean.len()].copy_from_slice(&ext_clean);

        if !short_alias_exists_in_table(dir_table, &candidate) {
            return Ok(candidate);
        }
    }

    Err(KernelError::AlreadyExists)
}

fn make_short_dir_slot(
    short_name: &[u8; 11],
    attr: u8,
    first_cluster: u32,
    size: u32,
) -> [u8; 32] {
    let mut entry = [0u8; 32];
    entry[0..11].copy_from_slice(short_name);
    entry[11] = attr;
    write_le_u16(&mut entry, 20, ((first_cluster >> 16) & 0xFFFF) as u16);
    write_le_u16(&mut entry, 26, (first_cluster & 0xFFFF) as u16);
    write_le_u32(&mut entry, 28, size);
    entry
}

fn build_dir_entry_slots(
    name: &str,
    dir_table: &[u8],
    attr: u8,
    first_cluster: u32,
    size: u32,
) -> Result<Vec<[u8; 32]>, KernelError> {
    validate_vfat_name(name)?;

    if let Some(short) = try_encode_strict_upper_83(name)
        && !short_alias_exists_in_table(dir_table, &short)
    {
        return Ok(vec![make_short_dir_slot(&short, attr, first_cluster, size)]);
    }

    let alias = generate_unique_short_alias(name, dir_table)?;
    let cksum = fat_checksum(&alias);
    let utf16: Vec<u16> = name.chars().map(|c| c as u16).collect();
    let nr_lfn = utf16.len().div_ceil(13);
    if nr_lfn == 0 || nr_lfn > 20 {
        return Err(KernelError::InvalidArgument);
    }

    let mut slots = Vec::with_capacity(nr_lfn + 1);
    for seq in (1..=nr_lfn).rev() {
        let mut slot = [0u8; 32];
        slot[0] = (seq as u8) | if seq == nr_lfn { 0x40 } else { 0 };
        slot[11] = ATTR_LFN;
        slot[12] = 0;
        slot[13] = cksum;
        write_le_u16(&mut slot, 26, 0);

        let base_idx = (seq - 1) * 13;
        for (k, &off) in LFN_CHAR_OFFSETS.iter().enumerate() {
            let u_idx = base_idx + k;
            let word = if u_idx < utf16.len() {
                utf16[u_idx]
            } else if u_idx == utf16.len() {
                0x0000
            } else {
                0xFFFF
            };
            write_le_u16(&mut slot, off, word);
        }
        slots.push(slot);
    }

    slots.push(make_short_dir_slot(&alias, attr, first_cluster, size));
    Ok(slots)
}

fn decode_short_name(raw: &[u8], nt_res: u8) -> String {
    let base = core::str::from_utf8(&raw[0..8]).unwrap_or("").trim_end();
    let ext = core::str::from_utf8(&raw[8..11]).unwrap_or("").trim_end();
    let lower_base = (nt_res & 0x08) != 0;
    let lower_ext = (nt_res & 0x10) != 0;
    let mut out = String::new();
    for b in base.bytes() {
        let ch = if lower_base { b.to_ascii_lowercase() } else { b };
        out.push(ch as char);
    }
    if !ext.is_empty() {
        out.push('.');
        for b in ext.bytes() {
            let ch = if lower_ext { b.to_ascii_lowercase() } else { b };
            out.push(ch as char);
        }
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

/// Truncates or zero-extends an existing file on the mounted root FAT32 volume.
pub fn truncate_file(path: &str, new_len: u64) -> Result<(), KernelError> {
    let guard = ROOT_VOLUME.lock_irqsave();
    let vol = guard.as_ref().ok_or(KernelError::NotFound)?;
    vol.truncate_file(path, new_len)
}

/// Creates a new directory on the mounted root FAT32 volume (with VFAT LFN support).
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

/// Renames or moves a file or directory on the mounted root FAT32 volume without copying data clusters.
pub fn rename_entry(
    old_path: &str,
    new_path: &str,
    replace_existing: bool,
) -> Result<(), KernelError> {
    let guard = ROOT_VOLUME.lock_irqsave();
    let vol = guard.as_ref().ok_or(KernelError::NotFound)?;
    vol.rename_entry(old_path, new_path, replace_existing)
}
