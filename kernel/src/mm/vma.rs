use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::error::KernelError;
use crate::mm::frame;
use crate::mm::paging::{self, PageFlags};
use crate::mm::{PAGE_SIZE, PhysAddr, USER_MAX_ADDR, VirtAddr, phys_to_virt};
use crate::object::KernelObject;

const DEFAULT_USER_ALLOC_BASE: u64 = 0x0000_1000_0000_0000;
const DEFAULT_KERNEL_VMA_BASE: u64 = 0xFFFF_C100_0000_0000;

/// Neutral VMA protection flags.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VmaPerms(u8);

impl VmaPerms {
    pub const READ: Self = Self(1 << 0);
    pub const WRITE: Self = Self(1 << 1);
    pub const EXEC: Self = Self(1 << 2);
    pub const USER: Self = Self(1 << 3);

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn to_page_flags(self) -> Result<PageFlags, KernelError> {
        if self.contains(Self::WRITE) && self.contains(Self::EXEC) {
            return Err(KernelError::PermissionDenied);
        }
        let accessible =
            self.contains(Self::READ) || self.contains(Self::WRITE) || self.contains(Self::EXEC);
        let mut flags = PageFlags::PRESENT;
        if self.contains(Self::WRITE) {
            flags = flags | PageFlags::WRITABLE;
        }
        // Only grant CPL3 access when at least one of R/W/X is enabled so
        // `PROT_NONE` pages fault in Ring 3 instead of remaining readable.
        if self.contains(Self::USER) && accessible {
            flags = flags | PageFlags::USER;
        }
        if !self.contains(Self::EXEC) {
            flags = flags | PageFlags::NO_EXECUTE;
        }
        Ok(flags)
    }
}

impl core::ops::BitOr for VmaPerms {
    type Output = Self;

    #[inline]
    fn bitor(self, rhs: Self) -> Self::Output {
        self.union(rhs)
    }
}

#[derive(Clone)]
#[allow(dead_code)]
pub enum VmaBacking {
    Anonymous,
    DeviceMmio(Option<Arc<dyn KernelObject>>),
    FileShared {
        object: Arc<dyn KernelObject>,
        offset: u64,
        writeback_len: usize,
    },
}

/// Distinguishes reserved address ranges from demand-paged and physically backed ones.
/// Supports lazy demand-zero paging (`DemandPaged`), two-phase Reserve+Commit (`Reserved`),
/// and eager mappings (`Committed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmaState {
    Reserved,
    DemandPaged,
    Committed,
}

#[derive(Clone)]
pub struct Vma {
    pub start: VirtAddr,
    pub end: VirtAddr,
    pub perms: VmaPerms,
    pub backing: VmaBacking,
    pub state: VmaState,
}

impl Vma {
    #[inline]
    pub const fn len(&self) -> usize {
        (self.end.as_u64() - self.start.as_u64()) as usize
    }

    #[inline]
    pub const fn contains_addr(&self, addr: VirtAddr) -> bool {
        addr.as_u64() >= self.start.as_u64() && addr.as_u64() < self.end.as_u64()
    }
}

/// Per-process neutral virtual address space descriptor.
pub struct AddressSpace {
    #[allow(dead_code)]
    pml4_phys: PhysAddr,
    vmas: Vec<Vma>,
}

impl AddressSpace {
    pub fn from_active_pml4() -> Self {
        Self {
            pml4_phys: paging::active_pml4(),
            vmas: Vec::new(),
        }
    }

    pub fn from_pml4(pml4_phys: PhysAddr) -> Self {
        Self {
            pml4_phys,
            vmas: Vec::new(),
        }
    }

    #[allow(dead_code)]
    pub const fn pml4_phys(&self) -> PhysAddr {
        self.pml4_phys
    }

    fn overlaps(&self, start: u64, end: u64) -> bool {
        self.vmas
            .iter()
            .any(|v| start < v.end.as_u64() && end > v.start.as_u64())
    }

    fn find_free_range(&self, len: u64, user: bool) -> Result<VirtAddr, KernelError> {
        let mut cursor = if user {
            DEFAULT_USER_ALLOC_BASE
        } else {
            DEFAULT_KERNEL_VMA_BASE
        };
        let limit = if user {
            USER_MAX_ADDR & !(PAGE_SIZE as u64 - 1)
        } else {
            0xFFFF_D000_0000_0000
        };

        for vma in &self.vmas {
            let v_start = vma.start.as_u64();
            let v_end = vma.end.as_u64();
            if v_end <= cursor {
                continue;
            }
            if cursor.checked_add(len).is_some_and(|end| end <= v_start) {
                return Ok(VirtAddr(cursor));
            }
            if v_end > cursor {
                cursor = v_end;
            }
        }

        let end = cursor.checked_add(len).ok_or(KernelError::OutOfMemory)?;
        if end <= limit {
            Ok(VirtAddr(cursor))
        } else {
            Err(KernelError::OutOfMemory)
        }
    }

    /// Reserves a non-overlapping virtual memory area in `Reserved` state.
    pub fn reserve(
        &mut self,
        hint: Option<VirtAddr>,
        len: usize,
        perms: VmaPerms,
        backing: VmaBacking,
    ) -> Result<VirtAddr, KernelError> {
        self.reserve_with_state(hint, len, perms, backing, VmaState::Reserved)
    }

    /// Reserves a non-overlapping virtual memory area in `DemandPaged` state
    /// so Ring 3 `#PF` (and `uaccess`) lazily allocate zeroed 4 KiB frames on first touch.
    pub fn reserve_demand_paged(
        &mut self,
        hint: Option<VirtAddr>,
        len: usize,
        perms: VmaPerms,
        backing: VmaBacking,
    ) -> Result<VirtAddr, KernelError> {
        self.reserve_with_state(hint, len, perms, backing, VmaState::DemandPaged)
    }

    fn reserve_with_state(
        &mut self,
        hint: Option<VirtAddr>,
        len: usize,
        perms: VmaPerms,
        backing: VmaBacking,
        state: VmaState,
    ) -> Result<VirtAddr, KernelError> {
        if len == 0 || (len % PAGE_SIZE) != 0 {
            return Err(KernelError::InvalidArgument);
        }
        // Validate W^X before reserving.
        let _ = perms.to_page_flags()?;

        let len_u64 = len as u64;
        let user = perms.contains(VmaPerms::USER);

        let start = match hint {
            Some(addr) => {
                if !addr.is_page_aligned() || !addr.is_canonical() {
                    return Err(KernelError::BadAddress);
                }
                let end = addr
                    .as_u64()
                    .checked_add(len_u64)
                    .ok_or(KernelError::BadAddress)?;
                if user && end > USER_MAX_ADDR {
                    return Err(KernelError::BadAddress);
                }
                if self.overlaps(addr.as_u64(), end) {
                    return Err(KernelError::AlreadyExists);
                }
                addr
            }
            None => self.find_free_range(len_u64, user)?,
        };

        let end = VirtAddr(
            start
                .as_u64()
                .checked_add(len_u64)
                .ok_or(KernelError::BadAddress)?,
        );

        let insert_idx = self
            .vmas
            .partition_point(|v| v.start.as_u64() < start.as_u64());
        self.vmas.insert(
            insert_idx,
            Vma {
                start,
                end,
                perms,
                backing,
                state,
            },
        );
        Ok(start)
    }

    /// Resolves a demand-zero page fault for a single 4 KiB page inside a
    /// `VmaState::DemandPaged` anonymous user VMA without heap allocation.
    pub fn fault_in_page(
        &self,
        page_addr: VirtAddr,
        require_writable: bool,
    ) -> Result<(), KernelError> {
        if !page_addr.is_page_aligned()
            || !page_addr.is_canonical()
            || page_addr.as_u64() > USER_MAX_ADDR
        {
            return Err(KernelError::BadAddress);
        }
        let vma = self.find_vma(page_addr).ok_or(KernelError::BadAddress)?;
        if vma.state != VmaState::DemandPaged
            || !matches!(vma.backing, VmaBacking::Anonymous)
            || !vma.perms.contains(VmaPerms::USER)
        {
            return Err(KernelError::PermissionDenied);
        }
        if require_writable {
            if !vma.perms.contains(VmaPerms::WRITE) {
                return Err(KernelError::PermissionDenied);
            }
        } else if !vma.perms.contains(VmaPerms::READ) && !vma.perms.contains(VmaPerms::WRITE) {
            return Err(KernelError::PermissionDenied);
        }

        // Another sibling thread sharing this `AddressSpace` may have mapped it concurrently.
        if paging::is_user_accessible(page_addr, require_writable) {
            return Ok(());
        }

        let flags = vma.perms.to_page_flags()?;
        let phys = frame::alloc_zeroed_frame()?;
        if paging::map_page(page_addr, phys, flags).is_err() {
            let _ = frame::dealloc_frame(phys);
            if paging::is_user_accessible(page_addr, require_writable) {
                return Ok(());
            }
            return Err(KernelError::OutOfMemory);
        }
        Ok(())
    }

    /// Splits any VMA containing `addr` strictly in its interior `(v.start, v.end)`
    /// into `[v.start, addr)` and `[addr, v.end)`, adjusting `FileShared` offsets.
    fn split_at(&mut self, addr: VirtAddr) {
        let a = addr.as_u64();
        if let Some(idx) = self
            .vmas
            .iter()
            .position(|v| v.start.as_u64() < a && a < v.end.as_u64())
        {
            let orig = self.vmas[idx].clone();
            let head_bytes = (a - orig.start.as_u64()) as usize;
            let (head_backing, tail_backing) = match &orig.backing {
                VmaBacking::Anonymous => (VmaBacking::Anonymous, VmaBacking::Anonymous),
                VmaBacking::DeviceMmio(obj) => (
                    VmaBacking::DeviceMmio(obj.clone()),
                    VmaBacking::DeviceMmio(obj.clone()),
                ),
                VmaBacking::FileShared {
                    object,
                    offset,
                    writeback_len,
                } => (
                    VmaBacking::FileShared {
                        object: Arc::clone(object),
                        offset: *offset,
                        writeback_len: (*writeback_len).min(head_bytes),
                    },
                    VmaBacking::FileShared {
                        object: Arc::clone(object),
                        offset: offset.saturating_add(head_bytes as u64),
                        writeback_len: writeback_len.saturating_sub(head_bytes),
                    },
                ),
            };
            self.vmas[idx].end = addr;
            self.vmas[idx].backing = head_backing;
            let tail = Vma {
                start: addr,
                end: orig.end,
                perms: orig.perms,
                backing: tail_backing,
                state: orig.state,
            };
            self.vmas.insert(idx + 1, tail);
        }
    }

    /// Verifies that `[start, end)` is completely covered by contiguous VMAs in `self.vmas`,
    /// returning the `[first_idx..last_idx_exclusive)` range after splitting at boundaries.
    fn isolate_subrange(&mut self, start: VirtAddr, end: VirtAddr) -> Result<(usize, usize), KernelError> {
        let s = start.as_u64();
        let e = end.as_u64();
        if s >= e {
            return Err(KernelError::InvalidArgument);
        }
        // Check contiguous coverage before mutating VMA list.
        let mut cursor = s;
        for v in &self.vmas {
            if v.end.as_u64() <= cursor {
                continue;
            }
            if v.start.as_u64() > cursor {
                return Err(KernelError::NotFound);
            }
            cursor = v.end.as_u64().min(e);
            if cursor == e {
                break;
            }
        }
        if cursor < e {
            return Err(KernelError::NotFound);
        }

        self.split_at(start);
        self.split_at(end);

        let first = self
            .vmas
            .iter()
            .position(|v| v.start.as_u64() == s)
            .ok_or(KernelError::NotFound)?;
        let last = self
            .vmas
            .iter()
            .position(|v| v.end.as_u64() == e)
            .ok_or(KernelError::NotFound)?
            + 1;
        Ok((first, last))
    }

    /// Commits physical backing for `[start, start+len)` inside one or more
    /// `Reserved` (or already `Committed`) VMAs, splitting VMA boundaries so
    /// untouched tail regions remain `Reserved`.
    pub fn commit(&mut self, start: VirtAddr, len: usize) -> Result<(), KernelError> {
        if len == 0 || (len % PAGE_SIZE) != 0 || !start.is_page_aligned() {
            return Err(KernelError::InvalidArgument);
        }
        let end_u64 = start
            .as_u64()
            .checked_add(len as u64)
            .ok_or(KernelError::BadAddress)?;
        let (first, last) = self.isolate_subrange(start, VirtAddr(end_u64))?;

        let mut mapped: Vec<VirtAddr> = Vec::new();
        for idx in first..last {
            let flags = self.vmas[idx].perms.to_page_flags()?;
            if self.vmas[idx].state == VmaState::Committed {
                continue;
            }
            let seg_start = self.vmas[idx].start.as_u64();
            let seg_pages = self.vmas[idx].len() / PAGE_SIZE;
            for i in 0..seg_pages {
                let vaddr = VirtAddr(seg_start + (i * PAGE_SIZE) as u64);
                if paging::translate(vaddr).is_some() {
                    let _ = paging::protect_page(vaddr, flags);
                    continue;
                }
                let phys = match frame::alloc_zeroed_frame() {
                    Ok(p) => p,
                    Err(err) => {
                        for rollback_v in mapped.drain(..) {
                            if let Ok(prev_p) = paging::unmap_page(rollback_v) {
                                let _ = frame::dealloc_frame(prev_p);
                            }
                        }
                        return Err(err.into());
                    }
                };
                if paging::map_page(vaddr, phys, flags).is_err() {
                    let _ = frame::dealloc_frame(phys);
                    for rollback_v in mapped.drain(..) {
                        if let Ok(prev_p) = paging::unmap_page(rollback_v) {
                            let _ = frame::dealloc_frame(prev_p);
                        }
                    }
                    return Err(KernelError::OutOfMemory);
                }
                mapped.push(vaddr);
            }
            self.vmas[idx].state = VmaState::Committed;
        }
        Ok(())
    }

    /// Clones VMA metadata into a new `AddressSpace` bound to `new_pml4`.
    pub fn clone_with_pml4(&self, new_pml4: PhysAddr) -> Self {
        Self {
            pml4_phys: new_pml4,
            vmas: self.vmas.clone(),
        }
    }

    /// Updates protection flags for `[start, start+len)` in the active PML4,
    /// splitting VMA boundaries and lazily committing any `Reserved` subranges
    /// being made accessible (supporting multi-chunk arena growth).
    pub fn protect(&mut self, start: VirtAddr, len: usize, new_perms: VmaPerms) -> Result<(), KernelError> {
        if len == 0 || (len % PAGE_SIZE) != 0 || !start.is_page_aligned() {
            return Err(KernelError::InvalidArgument);
        }
        let page_flags = new_perms.to_page_flags()?;
        let end_u64 = start
            .as_u64()
            .checked_add(len as u64)
            .ok_or(KernelError::BadAddress)?;
        let (first, last) = self.isolate_subrange(start, VirtAddr(end_u64))?;
        let accessible = new_perms.contains(VmaPerms::READ)
            || new_perms.contains(VmaPerms::WRITE)
            || new_perms.contains(VmaPerms::EXEC);

        for idx in first..last {
            self.vmas[idx].perms = new_perms;
            let seg_start = self.vmas[idx].start.as_u64();
            let seg_pages = self.vmas[idx].len() / PAGE_SIZE;

            if self.vmas[idx].state != VmaState::Committed {
                if !accessible {
                    continue;
                }
                let mut mapped: Vec<VirtAddr> = Vec::new();
                for i in 0..seg_pages {
                    let vaddr = VirtAddr(seg_start + (i * PAGE_SIZE) as u64);
                    if paging::translate(vaddr).is_some() {
                        paging::protect_page(vaddr, page_flags)?;
                        continue;
                    }
                    let phys = match frame::alloc_zeroed_frame() {
                        Ok(p) => p,
                        Err(err) => {
                            for rollback_v in mapped.drain(..) {
                                if let Ok(prev_p) = paging::unmap_page(rollback_v) {
                                    let _ = frame::dealloc_frame(prev_p);
                                }
                            }
                            return Err(err.into());
                        }
                    };
                    if paging::map_page(vaddr, phys, page_flags).is_err() {
                        let _ = frame::dealloc_frame(phys);
                        for rollback_v in mapped.drain(..) {
                            if let Ok(prev_p) = paging::unmap_page(rollback_v) {
                                let _ = frame::dealloc_frame(prev_p);
                            }
                        }
                        return Err(KernelError::OutOfMemory);
                    }
                    mapped.push(vaddr);
                }
                self.vmas[idx].state = VmaState::Committed;
            } else {
                for i in 0..seg_pages {
                    let vaddr = VirtAddr(seg_start + (i * PAGE_SIZE) as u64);
                    paging::protect_page(vaddr, page_flags)?;
                }
            }
        }
        Ok(())
    }

    /// Unmaps and removes all VMA subranges in `[start, start+len)`, flushing
    /// writable `FileShared` subranges before releasing physical frames.
    pub fn unmap(&mut self, start: VirtAddr, len: usize) -> Result<(), KernelError> {
        if len == 0 || (len % PAGE_SIZE) != 0 || !start.is_page_aligned() {
            return Err(KernelError::InvalidArgument);
        }
        let end_u64 = start
            .as_u64()
            .checked_add(len as u64)
            .ok_or(KernelError::BadAddress)?;
        let (first, last) = self.isolate_subrange(start, VirtAddr(end_u64))?;

        for vma in self.vmas.drain(first..last) {
            Self::flush_vma_whole(&vma);
            let is_borrowed = matches!(vma.backing, VmaBacking::DeviceMmio(_));
            if vma.state == VmaState::Committed || vma.state == VmaState::DemandPaged {
                let seg_start = vma.start.as_u64();
                let seg_pages = vma.len() / PAGE_SIZE;
                for i in 0..seg_pages {
                    let vaddr = VirtAddr(seg_start + (i * PAGE_SIZE) as u64);
                    if let Ok(phys) = paging::unmap_page(vaddr)
                        && !is_borrowed
                    {
                        let _ = frame::dealloc_frame(phys);
                    }
                }
            }
        }
        Ok(())
    }

    /// Unmaps any overlapping VMA subranges inside `[start, start+len)` without
    /// requiring full contiguous coverage (used by POSIX `MAP_FIXED` and `MREMAP_FIXED`).
    pub fn unmap_overlapping(&mut self, start: VirtAddr, len: usize) -> Result<(), KernelError> {
        if len == 0 || (len % PAGE_SIZE) != 0 || !start.is_page_aligned() {
            return Err(KernelError::InvalidArgument);
        }
        let s = start.as_u64();
        let e = s.checked_add(len as u64).ok_or(KernelError::BadAddress)?;
        self.split_at(start);
        self.split_at(VirtAddr(e));

        let mut i = 0usize;
        while i < self.vmas.len() {
            if self.vmas[i].start.as_u64() >= s && self.vmas[i].end.as_u64() <= e {
                let vma = self.vmas.remove(i);
                Self::flush_vma_whole(&vma);
                let is_borrowed = matches!(vma.backing, VmaBacking::DeviceMmio(_));
                if vma.state == VmaState::Committed || vma.state == VmaState::DemandPaged {
                    let seg_start = vma.start.as_u64();
                    let seg_pages = vma.len() / PAGE_SIZE;
                    for p in 0..seg_pages {
                        let vaddr = VirtAddr(seg_start + (p * PAGE_SIZE) as u64);
                        if let Ok(phys) = paging::unmap_page(vaddr)
                            && !is_borrowed
                        {
                            let _ = frame::dealloc_frame(phys);
                        }
                    }
                }
            } else {
                i += 1;
            }
        }
        Ok(())
    }

    /// Flushes dirty pages of a single `Vma` back to its `FileShared` object via HHDM.
    fn flush_vma_whole(vma: &Vma) {
        let _ = Self::flush_vma_range(vma, vma.start.as_u64(), vma.end.as_u64());
    }

    fn flush_vma_range(vma: &Vma, range_start: u64, range_end: u64) -> Result<(), KernelError> {
        if let VmaBacking::DeviceMmio(Some(ref object)) = vma.backing {
            return object.sync_device();
        }
        let VmaBacking::FileShared {
            ref object,
            offset,
            writeback_len,
        } = vma.backing
        else {
            return Ok(());
        };
        if writeback_len == 0 || !vma.perms.contains(VmaPerms::WRITE) || !object.is_writable_file()
        {
            return Ok(());
        }
        let v_start = vma.start.as_u64();
        let wb_end = v_start
            .saturating_add(writeback_len as u64)
            .min(vma.end.as_u64());
        let lo = range_start.max(v_start);
        let hi = range_end.min(wb_end);
        if lo >= hi {
            return Ok(());
        }

        let mut cur = lo;
        while cur < hi {
            let page_va = cur & !((PAGE_SIZE as u64) - 1);
            let page_off = (cur - page_va) as usize;
            let chunk = ((hi - cur) as usize).min(PAGE_SIZE - page_off);
            if let Some(pa) = paging::translate(VirtAddr(page_va))
                && let Ok(hhdm) = phys_to_virt(pa)
            {
                // SAFETY: `pa` is a mapped 4 KiB physical frame in the active PML4,
                // and `page_off + chunk <= PAGE_SIZE`.
                let slice = unsafe {
                    core::slice::from_raw_parts(hhdm.as_ptr::<u8>().add(page_off), chunk)
                };
                let rel = cur - v_start;
                object.pwrite(offset.saturating_add(rel), slice)?;
            }
            cur += chunk as u64;
        }
        Ok(())
    }

    /// Flushes all writable `FileShared` VMAs intersecting `[start, start+len)`
    /// (`msync` / `FlushViewOfFile`). When `len == 0`, flushes to the end of the
    /// VMA containing `start` (matching Win32 `FlushViewOfFile(base, 0)`).
    pub fn sync_range(&self, start: VirtAddr, len: usize) -> Result<(), KernelError> {
        let s = start.as_u64();
        if len == 0 {
            let vma = self.find_vma(start).ok_or(KernelError::OutOfMemory)?;
            return Self::flush_vma_range(vma, s, vma.end.as_u64());
        }
        if !start.is_page_aligned() {
            return Err(KernelError::InvalidArgument);
        }
        let aligned_len = (len + PAGE_SIZE - 1) & !(PAGE_SIZE - 1);
        let e = s
            .checked_add(aligned_len as u64)
            .ok_or(KernelError::BadAddress)?;

        // Verify contiguous VMA coverage per POSIX `msync` (`-ENOMEM` on unmapped gap).
        let mut cursor = s;
        for v in &self.vmas {
            if v.end.as_u64() <= cursor {
                continue;
            }
            if v.start.as_u64() > cursor {
                return Err(KernelError::OutOfMemory);
            }
            cursor = v.end.as_u64().min(e);
            if cursor == e {
                break;
            }
        }
        if cursor < e {
            return Err(KernelError::OutOfMemory);
        }

        for v in &self.vmas {
            if v.end.as_u64() > s && v.start.as_u64() < e {
                Self::flush_vma_range(v, s, e)?;
            }
        }
        Ok(())
    }

    /// Flushes and unmaps the entire VMA starting at `base` (Win32 `UnmapViewOfFile`).
    pub fn unmap_view(&mut self, base: VirtAddr) -> Result<(), KernelError> {
        let vma = self
            .vmas
            .iter()
            .find(|v| v.start == base)
            .ok_or(KernelError::InvalidArgument)?;
        let len = vma.len();
        self.unmap(base, len)
    }

    /// Flushes all writable `FileShared` / `DeviceMmio` VMAs in the active address space on process exit.
    pub fn flush_all_shared(&self) {
        for v in &self.vmas {
            Self::flush_vma_whole(v);
        }
    }

    /// Maps borrowed device/framebuffer physical frames directly into user space with
    /// `PageFlags::BORROWED_FRAME` (`MAP_SHARED` zero-copy `/dev/fb0`), retaining `object`
    /// so `msync`, `munmap`, and process exit synchronize the device automatically.
    pub fn map_device_frames(
        &mut self,
        hint: Option<VirtAddr>,
        perms: VmaPerms,
        fixed: bool,
        object: Arc<dyn KernelObject>,
        frames: &[PhysAddr],
    ) -> Result<VirtAddr, KernelError> {
        if frames.is_empty() {
            return Err(KernelError::InvalidArgument);
        }
        let mapping_len = frames
            .len()
            .checked_mul(PAGE_SIZE)
            .ok_or(KernelError::InvalidArgument)?;
        if fixed {
            let target = hint.ok_or(KernelError::InvalidArgument)?;
            if !target.is_page_aligned() {
                return Err(KernelError::InvalidArgument);
            }
            self.unmap_overlapping(target, mapping_len)?;
        }
        let page_flags = perms.to_page_flags()? | PageFlags::BORROWED_FRAME;
        let backing = VmaBacking::DeviceMmio(Some(object));
        let base = match self.reserve(hint, mapping_len, perms, backing.clone()) {
            Ok(va) => va,
            Err(_) if !fixed => self.reserve(None, mapping_len, perms, backing)?,
            Err(e) => return Err(e),
        };

        for (i, &phys) in frames.iter().enumerate() {
            let va = VirtAddr(base.as_u64() + (i * PAGE_SIZE) as u64);
            if paging::map_page(va, phys, page_flags).is_err() {
                for j in 0..i {
                    let prev_va = VirtAddr(base.as_u64() + (j * PAGE_SIZE) as u64);
                    let _ = paging::unmap_page(prev_va);
                }
                let _ = self.unmap(base, mapping_len);
                return Err(KernelError::OutOfMemory);
            }
        }
        if let Some(vma) = self.vmas.iter_mut().find(|v| v.start == base) {
            vma.state = VmaState::Committed;
        }
        Ok(base)
    }

    /// Maps `[0..mapping_len)` backed by `object` starting at `offset` in either
    /// private (`MAP_PRIVATE` / `FILE_MAP_COPY`) or shared (`MAP_SHARED` / `FILE_MAP_WRITE`)
    /// mode, pre-populating mapped frames via HHDM (so even `PROT_READ` views are populated cleanly).
    #[allow(clippy::too_many_arguments)]
    pub fn map_file_backed(
        &mut self,
        hint: Option<VirtAddr>,
        mapping_len: usize,
        writeback_len: usize,
        perms: VmaPerms,
        fixed: bool,
        object: Arc<dyn KernelObject>,
        offset: u64,
        shared: bool,
    ) -> Result<VirtAddr, KernelError> {
        if mapping_len == 0 || (mapping_len % PAGE_SIZE) != 0 {
            return Err(KernelError::InvalidArgument);
        }
        if fixed {
            let target = hint.ok_or(KernelError::InvalidArgument)?;
            if !target.is_page_aligned() {
                return Err(KernelError::InvalidArgument);
            }
            self.unmap_overlapping(target, mapping_len)?;
        }
        let backing = if shared {
            VmaBacking::FileShared {
                object: Arc::clone(&object),
                offset,
                writeback_len,
            }
        } else {
            VmaBacking::Anonymous
        };
        let base = match self.reserve(hint, mapping_len, perms, backing.clone()) {
            Ok(va) => va,
            Err(_) if !fixed => self.reserve(None, mapping_len, perms, backing)?,
            Err(e) => return Err(e),
        };
        if let Err(e) = self.commit(base, mapping_len) {
            let _ = self.unmap(base, mapping_len);
            return Err(e);
        }
        if shared {
            let pages = mapping_len / PAGE_SIZE;
            for i in 0..pages {
                let page_va = VirtAddr(base.as_u64() + (i * PAGE_SIZE) as u64);
                let _ = paging::mark_page_shared(page_va);
            }
        }

        // Populate initial file/section contents page-by-page via HHDM so read-only
        // (`PROT_READ` / `FILE_MAP_READ`) mappings are filled without user write perms.
        let pages = mapping_len / PAGE_SIZE;
        let max_fill = writeback_len.min(mapping_len);
        let mut filled = 0usize;
        for i in 0..pages {
            if filled >= max_fill {
                break;
            }
            let page_va = VirtAddr(base.as_u64() + (i * PAGE_SIZE) as u64);
            let Some(pa) = paging::translate(page_va) else {
                let _ = self.unmap(base, mapping_len);
                return Err(KernelError::BadAddress);
            };
            let hhdm = match phys_to_virt(pa) {
                Ok(h) => h,
                Err(_) => {
                    let _ = self.unmap(base, mapping_len);
                    return Err(KernelError::BadAddress);
                }
            };
            let want = (max_fill - filled).min(PAGE_SIZE);
            // SAFETY: `pa` is a freshly committed 4 KiB frame in the active PML4.
            let dst = unsafe { core::slice::from_raw_parts_mut(hhdm.as_mut_ptr::<u8>(), want) };
            let got = match object.pread(offset.saturating_add(filled as u64), dst) {
                Ok(n) => n,
                Err(e) => {
                    let _ = self.unmap(base, mapping_len);
                    return Err(e);
                }
            };
            filled += got;
            if got < want {
                break;
            }
        }
        Ok(base)
    }

    /// Resizes or relocates an existing VMA mapping (`mremap(25)`), copying
    /// physical page contents via HHDM when moving (`may_move == true`).
    pub fn remap(
        &mut self,
        old_start: VirtAddr,
        old_len: usize,
        new_len: usize,
        may_move: bool,
        fixed_new_addr: Option<VirtAddr>,
    ) -> Result<VirtAddr, KernelError> {
        if old_len == 0
            || new_len == 0
            || (old_len % PAGE_SIZE) != 0
            || (new_len % PAGE_SIZE) != 0
            || !old_start.is_page_aligned()
        {
            return Err(KernelError::InvalidArgument);
        }
        let old_end_u64 = old_start
            .as_u64()
            .checked_add(old_len as u64)
            .ok_or(KernelError::BadAddress)?;

        if let Some(new_va) = fixed_new_addr {
            if !may_move || !new_va.is_page_aligned() {
                return Err(KernelError::InvalidArgument);
            }
            let new_end_u64 = new_va
                .as_u64()
                .checked_add(new_len as u64)
                .ok_or(KernelError::BadAddress)?;
            if new_end_u64 > USER_MAX_ADDR {
                return Err(KernelError::BadAddress);
            }
            // POSIX / Linux `mremap`: old and fixed-new ranges must not overlap.
            if old_start.as_u64() < new_end_u64 && new_va.as_u64() < old_end_u64 {
                return Err(KernelError::InvalidArgument);
            }
        }

        // Verify `[old_start, old_end)` is covered by existing VMAs and capture permissions.
        let (first_idx, _last_idx) = self.isolate_subrange(old_start, VirtAddr(old_end_u64))?;
        let perms = self.vmas[first_idx].perms;
        let is_file_shared = matches!(self.vmas[first_idx].backing, VmaBacking::FileShared { .. });

        if fixed_new_addr.is_none() {
            if new_len == old_len {
                return Ok(old_start);
            }
            if new_len < old_len {
                let tail_start = VirtAddr(old_start.as_u64() + new_len as u64);
                self.unmap(tail_start, old_len - new_len)?;
                return Ok(old_start);
            }
            // Try in-place expansion if `[old_end, old_start + new_len)` is free and anonymous.
            if !is_file_shared
                && let Some(grown_end) = old_start.as_u64().checked_add(new_len as u64)
                && grown_end <= USER_MAX_ADDR
                && !self.overlaps(old_end_u64, grown_end)
            {
                let ext_va = VirtAddr(old_end_u64);
                let ext_len = new_len - old_len;
                self.reserve(Some(ext_va), ext_len, perms, VmaBacking::Anonymous)?;
                if let Err(e) = self.commit(ext_va, ext_len) {
                    let _ = self.unmap(ext_va, ext_len);
                    return Err(e);
                }
                return Ok(old_start);
            }
        }

        if !may_move {
            return Err(KernelError::OutOfMemory);
        }

        if let Some(target_va) = fixed_new_addr {
            self.unmap_overlapping(target_va, new_len)?;
        }

        // Preserve `FileShared` backing if relocating/shrinking a shared file mapping;
        // growing a `FileShared` mapping beyond `writeback_len` keeps original `writeback_len`.
        let new_backing = match &self.vmas[self
            .vmas
            .iter()
            .position(|v| v.start == old_start)
            .ok_or(KernelError::NotFound)?]
        .backing
        {
            VmaBacking::Anonymous => VmaBacking::Anonymous,
            VmaBacking::DeviceMmio(_) => return Err(KernelError::InvalidArgument),
            VmaBacking::FileShared {
                object,
                offset,
                writeback_len,
            } => VmaBacking::FileShared {
                object: Arc::clone(object),
                offset: *offset,
                writeback_len: (*writeback_len).min(new_len),
            },
        };

        let new_base = self.reserve(fixed_new_addr, new_len, perms, new_backing)?;
        if let Err(e) = self.commit(new_base, new_len) {
            let _ = self.unmap(new_base, new_len);
            return Err(e);
        }

        let copy_pages = old_len.min(new_len) / PAGE_SIZE;
        for i in 0..copy_pages {
            let src_va = VirtAddr(old_start.as_u64() + (i * PAGE_SIZE) as u64);
            let dst_va = VirtAddr(new_base.as_u64() + (i * PAGE_SIZE) as u64);
            if let (Some(src_pa), Some(dst_pa)) =
                (paging::translate(src_va), paging::translate(dst_va))
                && let (Ok(src_h), Ok(dst_h)) = (phys_to_virt(src_pa), phys_to_virt(dst_pa))
            {
                // SAFETY: `src_pa` and `dst_pa` are distinct mapped 4 KiB physical frames.
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        src_h.as_ptr::<u8>(),
                        dst_h.as_mut_ptr::<u8>(),
                        PAGE_SIZE,
                    );
                }
            }
        }

        let _ = self.unmap(old_start, old_len);
        Ok(new_base)
    }

    pub fn find_vma(&self, addr: VirtAddr) -> Option<&Vma> {
        self.vmas.iter().find(|v| v.contains_addr(addr))
    }

    /// Captures a lightweight `(start, end, perms, offset)` snapshot of all user VMAs
    /// for `/proc/<pid>/maps` and memory-region introspection (`VirtualQuery`).
    pub fn snapshot_vmas(&self) -> Vec<(u64, u64, VmaPerms, u64)> {
        let mut out = Vec::with_capacity(self.vmas.len());
        for v in &self.vmas {
            if !v.perms.contains(VmaPerms::USER) {
                continue;
            }
            let off = match v.backing {
                VmaBacking::FileShared { offset, .. } => offset,
                _ => 0,
            };
            out.push((v.start.as_u64(), v.end.as_u64(), v.perms, off));
        }
        out
    }
}
