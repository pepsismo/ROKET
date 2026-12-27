pub mod frame;
pub mod heap;
pub mod paging;
pub mod uaccess;
pub mod vma;

use core::sync::atomic::{AtomicU64, Ordering};

pub const PAGE_SIZE: usize = 4096;
pub const PAGE_SHIFT: usize = 12;
pub const PAGE_MASK: u64 = (PAGE_SIZE as u64) - 1;

/// Upper bound of canonical 48-bit user-space virtual addresses.
#[allow(dead_code)]
pub const USER_MAX_ADDR: u64 = 0x0000_7FFF_FFFF_FFFF;

static HHDM_OFFSET: AtomicU64 = AtomicU64::new(0);
static DEMAND_FAULT_COUNT: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MmError {
    NotInitialized,
    OutOfMemory,
    UnalignedAddress,
    InvalidAddress,
    AlreadyMapped,
    NotMapped,
    HugePageEncountered,
    DoubleFree,
    WxViolation,
}

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PhysAddr(pub u64);

impl PhysAddr {
    #[inline]
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    #[inline]
    pub const fn is_page_aligned(self) -> bool {
        (self.0 & PAGE_MASK) == 0
    }

    #[inline]
    pub const fn align_down(self) -> Self {
        Self(self.0 & !PAGE_MASK)
    }

    #[inline]
    pub const fn align_up(self) -> Option<Self> {
        match self.0.checked_add(PAGE_MASK) {
            Some(v) => Some(Self(v & !PAGE_MASK)),
            None => None,
        }
    }
}

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct VirtAddr(pub u64);

impl VirtAddr {
    #[inline]
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    #[inline]
    pub const fn as_ptr<T>(self) -> *const T {
        self.0 as *const T
    }

    #[inline]
    pub const fn as_mut_ptr<T>(self) -> *mut T {
        self.0 as *mut T
    }

    #[inline]
    pub const fn is_page_aligned(self) -> bool {
        (self.0 & PAGE_MASK) == 0
    }

    /// Returns `true` if `self` is a canonical 48-bit x86_64 virtual address.
    #[inline]
    pub const fn is_canonical(self) -> bool {
        let top = self.0 >> 47;
        top == 0 || top == 0x1_FFFF
    }

    #[inline]
    pub const fn l4_index(self) -> usize {
        ((self.0 >> 39) & 0x1FF) as usize
    }

    #[inline]
    pub const fn l3_index(self) -> usize {
        ((self.0 >> 30) & 0x1FF) as usize
    }

    #[inline]
    pub const fn l2_index(self) -> usize {
        ((self.0 >> 21) & 0x1FF) as usize
    }

    #[inline]
    pub const fn l1_index(self) -> usize {
        ((self.0 >> 12) & 0x1FF) as usize
    }
}

/// Records the Limine Higher-Half Direct Map (HHDM) base offset once at boot.
pub fn init_hhdm(offset: u64) -> Result<(), MmError> {
    if offset == 0 || (offset & PAGE_MASK) != 0 {
        return Err(MmError::InvalidAddress);
    }
    HHDM_OFFSET.store(offset, Ordering::Release);
    Ok(())
}

/// Returns the active HHDM offset, or `Err(MmError::NotInitialized)` if unset.
#[inline]
pub fn hhdm_offset() -> Result<u64, MmError> {
    let offset = HHDM_OFFSET.load(Ordering::Acquire);
    if offset == 0 {
        Err(MmError::NotInitialized)
    } else {
        Ok(offset)
    }
}

/// Translates a physical address to its kernel virtual address via the HHDM.
#[inline]
pub fn phys_to_virt(phys: PhysAddr) -> Result<VirtAddr, MmError> {
    let offset = hhdm_offset()?;
    let virt = offset
        .checked_add(phys.as_u64())
        .ok_or(MmError::InvalidAddress)?;
    Ok(VirtAddr(virt))
}

/// Attempts to resolve a non-present user-space page fault inside a
/// `VmaState::DemandPaged` VMA belonging to the currently executing process.
/// Safe to invoke from the Ring 3 `#PF` exception path (zero heap allocation,
/// IRQ-safe spinlocks only) as well as `uaccess::validate_user_range`.
pub fn try_fault_in_user_page(
    fault_addr: VirtAddr,
    require_writable: bool,
) -> Result<(), crate::error::KernelError> {
    let page_addr = VirtAddr(fault_addr.as_u64() & !PAGE_MASK);
    let proc = crate::task::current_process().ok_or(crate::error::KernelError::BadAddress)?;
    proc.address_space
        .lock_irqsave()
        .fault_in_page(page_addr, require_writable)?;
    DEMAND_FAULT_COUNT.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

/// Total number of Ring 3 / `uaccess` demand-paged faults resolved since boot.
#[allow(dead_code)]
pub fn demand_fault_count() -> u64 {
    DEMAND_FAULT_COUNT.load(Ordering::Relaxed)
}
