use alloc::vec::Vec;

use crate::error::KernelError;
use crate::mm::frame;
use crate::mm::paging::{self, PageFlags};
use crate::mm::{PAGE_SIZE, PhysAddr, USER_MAX_ADDR, VirtAddr};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum VmaBacking {
    Anonymous,
    DeviceMmio,
    FileBacked { object_id: u64, offset: u64 },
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
            || vma.backing != VmaBacking::Anonymous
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
    /// into `[v.start, addr)` and `[addr, v.end)` with identical metadata.
    fn split_at(&mut self, addr: VirtAddr) {
        let a = addr.as_u64();
        if let Some(idx) = self
            .vmas
            .iter()
            .position(|v| v.start.as_u64() < a && a < v.end.as_u64())
        {
            let orig = self.vmas[idx];
            self.vmas[idx].end = addr;
            let tail = Vma {
                start: addr,
                end: orig.end,
                perms: orig.perms,
                backing: orig.backing,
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

    /// Unmaps and removes all VMA subranges in `[start, start+len)`, freeing
    /// physical frames only for `Committed` subranges (`O(1)` for `Reserved` arenas).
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
            if vma.state == VmaState::Committed || vma.state == VmaState::DemandPaged {
                let seg_start = vma.start.as_u64();
                let seg_pages = vma.len() / PAGE_SIZE;
                for i in 0..seg_pages {
                    let vaddr = VirtAddr(seg_start + (i * PAGE_SIZE) as u64);
                    if let Ok(phys) = paging::unmap_page(vaddr) {
                        let _ = frame::dealloc_frame(phys);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn find_vma(&self, addr: VirtAddr) -> Option<&Vma> {
        self.vmas.iter().find(|v| v.contains_addr(addr))
    }
}
