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
        let mut flags = PageFlags::PRESENT;
        if self.contains(Self::WRITE) {
            flags = flags | PageFlags::WRITABLE;
        }
        if self.contains(Self::USER) {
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

/// Distinguishes reserved address ranges from physically backed (committed) ones.
/// Supports both direct commit (Linux/macOS) and two-phase Reserve+Commit (Windows).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmaState {
    Reserved,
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
                state: VmaState::Reserved,
            },
        );
        Ok(start)
    }

    /// Commits physical backing for `[start, start+len)` inside a Reserved
    /// VMA by allocating zeroed frames and mapping them into the active page
    /// tables (lazy commit: ranges never committed never consume frames).
    /// Re-committing an already mapped page is a no-op. On failure the pages
    /// mapped by this call are rolled back.
    pub fn commit(&mut self, start: VirtAddr, len: usize) -> Result<(), KernelError> {
        if len == 0 || (len % PAGE_SIZE) != 0 || !start.is_page_aligned() {
            return Err(KernelError::InvalidArgument);
        }

        let idx = self
            .vmas
            .iter()
            .position(|v| {
                v.start.as_u64() <= start.as_u64()
                    && start.as_u64() + len as u64 <= v.end.as_u64()
            })
            .ok_or(KernelError::NotFound)?;

        let flags = self.vmas[idx].perms.to_page_flags()?;
        let page_count = len / PAGE_SIZE;
        let mut mapped: alloc::vec::Vec<VirtAddr> = alloc::vec::Vec::new();

        for i in 0..page_count {
            let vaddr = VirtAddr(start.as_u64() + (i * PAGE_SIZE) as u64);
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

            match paging::map_page(vaddr, phys, flags) {
                Ok(()) => mapped.push(vaddr),
                Err(_) => {
                    let already_mapped = paging::is_user_accessible(vaddr, false);
                    let _ = frame::dealloc_frame(phys);
                    if already_mapped {
                        continue;
                    }
                    for rollback_v in mapped.drain(..) {
                        if let Ok(prev_p) = paging::unmap_page(rollback_v) {
                            let _ = frame::dealloc_frame(prev_p);
                        }
                    }
                    return Err(KernelError::OutOfMemory);
                }
            }
        }

        self.vmas[idx].state = VmaState::Committed;
        Ok(())
    }

    /// Clones VMA metadata into a new `AddressSpace` bound to `new_pml4`.
    pub fn clone_with_pml4(&self, new_pml4: PhysAddr) -> Self {
        Self {
            pml4_phys: new_pml4,
            vmas: self.vmas.clone(),
        }
    }

    /// Updates protection flags for `[start, start+len)` in the active PML4.
    /// Ranges inside a still-Reserved VMA are committed first (physically
    /// backed with the new permissions), mirroring Windows `VirtualAlloc`
    /// MEM_COMMIT and POSIX `mprotect` on a `PROT_NONE` reservation.
    pub fn protect(&mut self, start: VirtAddr, len: usize, new_perms: VmaPerms) -> Result<(), KernelError> {
        if len == 0 || (len % PAGE_SIZE) != 0 || !start.is_page_aligned() {
            return Err(KernelError::InvalidArgument);
        }
        // Lazily commit any Reserved range being made accessible.
        let idx = self
            .vmas
            .iter()
            .position(|v| {
                v.start.as_u64() <= start.as_u64()
                    && start.as_u64() + len as u64 <= v.end.as_u64()
            })
            .ok_or(KernelError::NotFound)?;
        if self.vmas[idx].state == VmaState::Reserved {
            self.vmas[idx].perms = new_perms;
            return self.commit(start, len);
        }
        let page_flags = new_perms.to_page_flags()?;
        let page_count = len / PAGE_SIZE;
        for i in 0..page_count {
            let vaddr = VirtAddr(start.as_u64() + (i * PAGE_SIZE) as u64);
            paging::protect_page(vaddr, page_flags)?;
        }
        if let Some(vma) = self.vmas.iter_mut().find(|v| v.start == start && v.len() == len) {
            vma.perms = new_perms;
        }
        Ok(())
    }

    /// Unmaps (if committed) and removes a VMA, returning its frames to the allocator.
    pub fn unmap(&mut self, start: VirtAddr, len: usize) -> Result<(), KernelError> {
        if len == 0 || (len % PAGE_SIZE) != 0 || !start.is_page_aligned() {
            return Err(KernelError::InvalidArgument);
        }

        let idx = self
            .vmas
            .iter()
            .position(|v| v.start == start && v.len() == len)
            .ok_or(KernelError::NotFound)?;

        let vma = self.vmas.remove(idx);
        if vma.state == VmaState::Committed {
            let page_count = len / PAGE_SIZE;
            for i in 0..page_count {
                let vaddr = VirtAddr(start.as_u64() + (i * PAGE_SIZE) as u64);
                if let Ok(phys) = paging::unmap_page(vaddr) {
                    let _ = frame::dealloc_frame(phys);
                }
            }
        }
        Ok(())
    }

    pub fn find_vma(&self, addr: VirtAddr) -> Option<&Vma> {
        self.vmas.iter().find(|v| v.contains_addr(addr))
    }
}
