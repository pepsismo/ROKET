use core::arch::asm;
use core::mem::size_of;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::mm::frame;
use crate::mm::{MmError, PAGE_MASK, PAGE_SIZE, PhysAddr, VirtAddr, phys_to_virt};
use crate::sync::spinlock::SpinLock;

const PHYS_ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;
const IA32_EFER_MSR: u32 = 0xC000_0080;
const EFER_NXE_BIT: u64 = 1 << 11;

static COW_FAULT_COUNT: AtomicU64 = AtomicU64::new(0);

/// x86_64 4-level page table flags.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageFlags(pub u64);

impl PageFlags {
    pub const PRESENT: Self = Self(1 << 0);
    pub const WRITABLE: Self = Self(1 << 1);
    pub const USER: Self = Self(1 << 2);
    #[allow(dead_code)]
    pub const WRITE_THROUGH: Self = Self(1 << 3);
    #[allow(dead_code)]
    pub const NO_CACHE: Self = Self(1 << 4);
    pub const HUGE_PAGE: Self = Self(1 << 7);
    /// Software PTE bit (architecturally ignored bit 9) marking a shared device/MMIO
    /// frame that is NOT owned by the process and must NOT be returned to `FRAME_ALLOCATOR`.
    pub const BORROWED_FRAME: Self = Self(1 << 9);
    /// Software PTE bit (architecturally ignored bit 10) marking a private Copy-on-Write
    /// user page shared across `fork()` (mapped read-only until first write fault).
    pub const COW: Self = Self(1 << 10);
    /// Software PTE bit (architecturally ignored bit 11) marking a `MAP_SHARED`
    /// refcounted frame that must remain shared writable across `fork()`.
    pub const SHARED_FRAME: Self = Self(1 << 11);
    pub const NO_EXECUTE: Self = Self(1 << 63);

    #[inline]
    pub const fn bits(self) -> u64 {
        self.0
    }

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[inline]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
}

impl core::ops::BitOr for PageFlags {
    type Output = Self;

    #[inline]
    fn bitor(self, rhs: Self) -> Self::Output {
        self.union(rhs)
    }
}

#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct PageTableEntry(u64);

impl PageTableEntry {
    #[inline]
    pub const fn raw(self) -> u64 {
        self.0
    }

    #[inline]
    pub const fn is_present(self) -> bool {
        (self.0 & PageFlags::PRESENT.bits()) != 0
    }

    #[inline]
    pub const fn is_huge(self) -> bool {
        (self.0 & PageFlags::HUGE_PAGE.bits()) != 0
    }

    #[inline]
    pub const fn addr(self) -> PhysAddr {
        PhysAddr(self.0 & PHYS_ADDR_MASK)
    }

    #[inline]
    pub fn set(&mut self, phys: PhysAddr, flags: PageFlags) {
        self.0 = (phys.as_u64() & PHYS_ADDR_MASK) | flags.bits();
    }

    #[inline]
    pub fn clear(&mut self) {
        self.0 = 0;
    }
}

#[repr(C, align(4096))]
pub struct PageTable {
    pub entries: [PageTableEntry; 512],
}

const _: () = assert!(size_of::<PageTableEntry>() == 8);
const _: () = assert!(size_of::<PageTable>() == 4096);

static PAGING_LOCK: SpinLock<()> = SpinLock::new(());

/// Returns the physical address of the active PML4 table from `CR3`.
#[inline]
pub fn active_pml4() -> PhysAddr {
    let cr3: u64;
    // SAFETY: Reading CR3 in CPL0 is valid and returns the active PML4 base.
    unsafe {
        asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack, preserves_flags));
    }
    PhysAddr(cr3 & PHYS_ADDR_MASK)
}

/// Invalidates the TLB entry for a single virtual address.
#[inline]
pub fn invlpg(virt: VirtAddr) {
    // SAFETY: `invlpg` in CPL0 flushes the TLB entry for `virt` without
    // modifying memory contents.
    unsafe {
        asm!("invlpg [{}]", in(reg) virt.as_u64(), options(nostack, preserves_flags));
    }
}

/// Returns `true` if `IA32_EFER.NXE` (No-Execute Enable) is active.
pub fn is_nxe_enabled() -> bool {
    let low: u32;
    let high: u32;
    // SAFETY: Reading `IA32_EFER` (MSR 0xC000_0080) is valid in 64-bit CPL0.
    unsafe {
        asm!(
            "rdmsr",
            in("ecx") IA32_EFER_MSR,
            out("eax") low,
            out("edx") high,
            options(nomem, nostack, preserves_flags),
        );
    }
    let efer = (u64::from(high) << 32) | u64::from(low);
    (efer & EFER_NXE_BIT) != 0
}

/// Accesses a page table at `phys` via the HHDM.
///
/// # Safety
/// Caller must hold `PAGING_LOCK` and guarantee `phys` points to a valid,
/// 4 KiB-aligned page table frame.
unsafe fn table_mut<'a>(phys: PhysAddr) -> Result<&'a mut PageTable, MmError> {
    let virt = phys_to_virt(phys)?;
    // SAFETY: Caller guarantees `phys` is a valid page-aligned `PageTable` and
    // `PAGING_LOCK` serializes mutable access.
    Ok(unsafe { &mut *virt.as_mut_ptr::<PageTable>() })
}

/// Accesses a page table at `phys` for read-only traversal via the HHDM.
///
/// # Safety
/// Caller must hold `PAGING_LOCK` and guarantee `phys` points to a valid,
/// 4 KiB-aligned page table frame.
unsafe fn table_ref<'a>(phys: PhysAddr) -> Result<&'a PageTable, MmError> {
    let virt = phys_to_virt(phys)?;
    // SAFETY: Caller guarantees `phys` is a valid page-aligned `PageTable` and
    // `PAGING_LOCK` serializes concurrent updates.
    Ok(unsafe { &*virt.as_ptr::<PageTable>() })
}

/// Descends one level of the page table hierarchy, allocating a zeroed child
/// table if the entry is not yet present.
///
/// # Safety
/// Caller must hold `PAGING_LOCK` and `table_phys` must be a valid page table.
unsafe fn ensure_next_table(
    table_phys: PhysAddr,
    index: usize,
    user_accessible: bool,
) -> Result<PhysAddr, MmError> {
    // SAFETY: Caller upholds `PAGING_LOCK` and valid `table_phys`.
    let table = unsafe { table_mut(table_phys)? };
    let entry = &mut table.entries[index];

    if entry.is_present() {
        if entry.is_huge() {
            return Err(MmError::HugePageEncountered);
        }
        if user_accessible && (entry.raw() & PageFlags::USER.bits()) == 0 {
            let updated_flags = PageFlags(entry.raw() & !PHYS_ADDR_MASK) | PageFlags::USER;
            entry.set(entry.addr(), updated_flags);
        }
        return Ok(entry.addr());
    }

    let next_phys = frame::alloc_zeroed_frame()?;
    let mut parent_flags = PageFlags::PRESENT | PageFlags::WRITABLE;
    if user_accessible {
        parent_flags = parent_flags | PageFlags::USER;
    }
    entry.set(next_phys, parent_flags);
    Ok(next_phys)
}

/// Switches the active address space by loading `pml4_phys` into `CR3`.
///
/// # Safety
/// `pml4_phys` must be a valid, 4 KiB-aligned PML4 table that maps the active
/// kernel higher-half (`entries[256..512]`).
pub unsafe fn switch_address_space(pml4_phys: PhysAddr) {
    // SAFETY: Caller guarantees `pml4_phys` is a valid PML4 with kernel mappings.
    unsafe {
        asm!("mov cr3, {}", in(reg) pml4_phys.as_u64() & PHYS_ADDR_MASK, options(nostack, preserves_flags));
    }
}

/// Creates a new user-process PML4 by cloning higher-half kernel entries
/// (`256..512`) from the active PML4 while leaving lower-half (`0..256`) empty.
pub fn create_user_pml4() -> Result<PhysAddr, MmError> {
    let new_pml4_phys = frame::alloc_zeroed_frame()?;
    let _guard = PAGING_LOCK.lock_irqsave();
    let cur_pml4_phys = active_pml4();

    // SAFETY: `PAGING_LOCK` is held; both `cur_pml4_phys` and `new_pml4_phys`
    // are valid 4 KiB-aligned PML4 tables accessible via HHDM.
    unsafe {
        let cur = table_ref(cur_pml4_phys)?;
        let dst = table_mut(new_pml4_phys)?;
        let mut i = 256;
        while i < 512 {
            dst.entries[i] = cur.entries[i];
            i += 1;
        }
    }

    Ok(new_pml4_phys)
}

/// Maps a single 4 KiB virtual page `virt` to physical frame `phys` inside the
/// specified `pml4_phys`, enforcing W^X (`WRITABLE` requires `NO_EXECUTE`).
pub fn map_page_in(
    pml4_phys: PhysAddr,
    virt: VirtAddr,
    phys: PhysAddr,
    mut flags: PageFlags,
) -> Result<(), MmError> {
    if !virt.is_canonical() {
        return Err(MmError::InvalidAddress);
    }
    if !virt.is_page_aligned() || !phys.is_page_aligned() {
        return Err(MmError::UnalignedAddress);
    }
    if flags.contains(PageFlags::WRITABLE) && !flags.contains(PageFlags::NO_EXECUTE) {
        return Err(MmError::WxViolation);
    }
    if !is_nxe_enabled() {
        flags = flags.without(PageFlags::NO_EXECUTE);
    }

    let _guard = PAGING_LOCK.lock_irqsave();
    let user = flags.contains(PageFlags::USER);

    // SAFETY: `PAGING_LOCK` is held and `pml4_phys` is a valid PML4 table.
    let l3 = unsafe { ensure_next_table(pml4_phys, virt.l4_index(), user)? };
    // SAFETY: `l3` was validated/created as a valid PDPT under `PAGING_LOCK`.
    let l2 = unsafe { ensure_next_table(l3, virt.l3_index(), user)? };
    // SAFETY: `l2` was validated/created as a valid PD under `PAGING_LOCK`.
    let l1 = unsafe { ensure_next_table(l2, virt.l2_index(), user)? };
    // SAFETY: `l1` was validated/created as a valid PT under `PAGING_LOCK`.
    let pt = unsafe { table_mut(l1)? };

    let pte = &mut pt.entries[virt.l1_index()];
    if pte.is_present() {
        return Err(MmError::AlreadyMapped);
    }

    pte.set(phys, flags | PageFlags::PRESENT);
    if pml4_phys == active_pml4() {
        invlpg(virt);
    }
    Ok(())
}

/// Maps a single 4 KiB virtual page `virt` to physical frame `phys` in the
/// active PML4 address space, enforcing W^X (`WRITABLE` requires `NO_EXECUTE`).
pub fn map_page(virt: VirtAddr, phys: PhysAddr, flags: PageFlags) -> Result<(), MmError> {
    map_page_in(active_pml4(), virt, phys, flags)
}

/// Checks whether `virt` is mapped as `PRESENT` and `USER`-accessible (and
/// `WRITABLE` when `require_writable` is true) in the active PML4.
pub fn is_user_accessible(virt: VirtAddr, require_writable: bool) -> bool {
    if !virt.is_canonical() {
        return false;
    }

    let _guard = PAGING_LOCK.lock_irqsave();
    let l4_phys = active_pml4();

    // SAFETY: `PAGING_LOCK` is held and `l4_phys` is the active PML4.
    let l4 = match unsafe { table_ref(l4_phys) } {
        Ok(t) => t,
        Err(_) => return false,
    };
    let e4 = l4.entries[virt.l4_index()];
    if !e4.is_present() || (e4.raw() & PageFlags::USER.bits()) == 0 {
        return false;
    }

    // SAFETY: `e4` is present and points to a valid PDPT.
    let l3 = match unsafe { table_ref(e4.addr()) } {
        Ok(t) => t,
        Err(_) => return false,
    };
    let e3 = l3.entries[virt.l3_index()];
    if !e3.is_present() || (e3.raw() & PageFlags::USER.bits()) == 0 {
        return false;
    }
    if e3.is_huge() {
        return !require_writable || (e3.raw() & PageFlags::WRITABLE.bits()) != 0;
    }

    // SAFETY: `e3` is present, non-huge, and points to a valid PD.
    let l2 = match unsafe { table_ref(e3.addr()) } {
        Ok(t) => t,
        Err(_) => return false,
    };
    let e2 = l2.entries[virt.l2_index()];
    if !e2.is_present() || (e2.raw() & PageFlags::USER.bits()) == 0 {
        return false;
    }
    if e2.is_huge() {
        return !require_writable || (e2.raw() & PageFlags::WRITABLE.bits()) != 0;
    }

    // SAFETY: `e2` is present, non-huge, and points to a valid PT.
    let l1 = match unsafe { table_ref(e2.addr()) } {
        Ok(t) => t,
        Err(_) => return false,
    };
    let e1 = l1.entries[virt.l1_index()];
    if !e1.is_present() || (e1.raw() & PageFlags::USER.bits()) == 0 {
        return false;
    }
    !require_writable || (e1.raw() & PageFlags::WRITABLE.bits()) != 0
}

/// Updates the page table flags for an existing 4 KiB mapping at `virt` in the
/// active PML4, enforcing W^X and flushing the TLB entry with `invlpg`.
pub fn protect_page(virt: VirtAddr, mut flags: PageFlags) -> Result<(), MmError> {
    if !virt.is_canonical() {
        return Err(MmError::InvalidAddress);
    }
    if !virt.is_page_aligned() {
        return Err(MmError::UnalignedAddress);
    }
    if flags.contains(PageFlags::WRITABLE) && !flags.contains(PageFlags::NO_EXECUTE) {
        return Err(MmError::WxViolation);
    }
    if !is_nxe_enabled() {
        flags = flags.without(PageFlags::NO_EXECUTE);
    }

    let _guard = PAGING_LOCK.lock_irqsave();
    let l4_phys = active_pml4();

    // SAFETY: `PAGING_LOCK` is held and `l4_phys` is the active PML4.
    let l4 = unsafe { table_ref(l4_phys)? };
    let e4 = l4.entries[virt.l4_index()];
    if !e4.is_present() {
        return Err(MmError::NotMapped);
    }
    // SAFETY: `e4` points to a valid PDPT.
    let l3 = unsafe { table_ref(e4.addr())? };
    let e3 = l3.entries[virt.l3_index()];
    if !e3.is_present() {
        return Err(MmError::NotMapped);
    }
    if e3.is_huge() {
        return Err(MmError::HugePageEncountered);
    }
    // SAFETY: `e3` points to a valid PD.
    let l2 = unsafe { table_ref(e3.addr())? };
    let e2 = l2.entries[virt.l2_index()];
    if !e2.is_present() {
        return Err(MmError::NotMapped);
    }
    if e2.is_huge() {
        return Err(MmError::HugePageEncountered);
    }
    // SAFETY: `e2` points to a valid PT.
    let l1 = unsafe { table_mut(e2.addr())? };
    let pte = &mut l1.entries[virt.l1_index()];
    if !pte.is_present() {
        return Err(MmError::NotMapped);
    }

    let phys = pte.addr();
    let keep_mask = PageFlags::BORROWED_FRAME.bits() | PageFlags::SHARED_FRAME.bits();
    let preserved = PageFlags(pte.raw() & keep_mask);
    if preserved.bits() == 0
        && flags.contains(PageFlags::WRITABLE)
        && frame::frame_refcount(phys) > 1
    {
        flags = flags.without(PageFlags::WRITABLE) | PageFlags::COW;
    }
    pte.set(phys, flags | preserved | PageFlags::PRESENT);
    invlpg(virt);
    Ok(())
}

/// Marks an existing 4 KiB PTE at `virt` in the active PML4 with `PageFlags::SHARED_FRAME`
/// so `MAP_SHARED` file/section pages remain shared across `fork()` instead of CoW.
pub fn mark_page_shared(virt: VirtAddr) -> Result<(), MmError> {
    if !virt.is_canonical() || !virt.is_page_aligned() {
        return Err(MmError::UnalignedAddress);
    }
    let _guard = PAGING_LOCK.lock_irqsave();
    let l4_phys = active_pml4();
    // SAFETY: `PAGING_LOCK` is held and `l4_phys` is the active PML4.
    let l4 = unsafe { table_ref(l4_phys)? };
    let e4 = l4.entries[virt.l4_index()];
    if !e4.is_present() {
        return Err(MmError::NotMapped);
    }
    // SAFETY: `e4` points to a valid PDPT.
    let l3 = unsafe { table_ref(e4.addr())? };
    let e3 = l3.entries[virt.l3_index()];
    if !e3.is_present() || e3.is_huge() {
        return Err(MmError::NotMapped);
    }
    // SAFETY: `e3` points to a valid PD.
    let l2 = unsafe { table_ref(e3.addr())? };
    let e2 = l2.entries[virt.l2_index()];
    if !e2.is_present() || e2.is_huge() {
        return Err(MmError::NotMapped);
    }
    // SAFETY: `e2` points to a valid PT.
    let l1 = unsafe { table_mut(e2.addr())? };
    let pte = &mut l1.entries[virt.l1_index()];
    if !pte.is_present() {
        return Err(MmError::NotMapped);
    }
    let phys = pte.addr();
    let cur_flags = PageFlags(pte.raw() & !PHYS_ADDR_MASK);
    pte.set(
        phys,
        (cur_flags | PageFlags::SHARED_FRAME).without(PageFlags::COW),
    );
    Ok(())
}

/// Resolves a Copy-on-Write (`PageFlags::COW`) page at `virt` inside `pml4_phys`.
///
/// - Returns `Ok(true)` if a `COW` PTE was upgraded to private `WRITABLE` (either
///   in-place when `refcount == 1` or by allocating + copying a fresh 4 KiB frame).
/// - Returns `Ok(false)` if the PTE is already `PRESENT | USER | WRITABLE` (e.g.
///   concurrently resolved by a sibling thread).
/// - Returns `Err(...)` if the address is unmapped or genuinely read-only (`!COW`).
pub fn resolve_cow_fault_in(pml4_phys: PhysAddr, virt: VirtAddr) -> Result<bool, MmError> {
    if !virt.is_canonical() {
        return Err(MmError::InvalidAddress);
    }
    let page_virt = VirtAddr(virt.as_u64() & !PAGE_MASK);

    let _guard = PAGING_LOCK.lock_irqsave();
    // SAFETY: `PAGING_LOCK` is held and `pml4_phys` is a valid PML4.
    let l4 = unsafe { table_ref(pml4_phys)? };
    let e4 = l4.entries[page_virt.l4_index()];
    if !e4.is_present() || (e4.raw() & PageFlags::USER.bits()) == 0 {
        return Err(MmError::NotMapped);
    }
    // SAFETY: `e4` points to a valid PDPT.
    let l3 = unsafe { table_ref(e4.addr())? };
    let e3 = l3.entries[page_virt.l3_index()];
    if !e3.is_present() || e3.is_huge() || (e3.raw() & PageFlags::USER.bits()) == 0 {
        return Err(MmError::NotMapped);
    }
    // SAFETY: `e3` points to a valid PD.
    let l2 = unsafe { table_ref(e3.addr())? };
    let e2 = l2.entries[page_virt.l2_index()];
    if !e2.is_present() || e2.is_huge() || (e2.raw() & PageFlags::USER.bits()) == 0 {
        return Err(MmError::NotMapped);
    }
    // SAFETY: `e2` points to a valid PT.
    let l1 = unsafe { table_mut(e2.addr())? };
    let pte = &mut l1.entries[page_virt.l1_index()];
    if !pte.is_present() || (pte.raw() & PageFlags::USER.bits()) == 0 {
        return Err(MmError::NotMapped);
    }

    let cur_flags = PageFlags(pte.raw() & !PHYS_ADDR_MASK);
    if !cur_flags.contains(PageFlags::COW) {
        if cur_flags.contains(PageFlags::WRITABLE) {
            return Ok(false);
        }
        return Err(MmError::WxViolation);
    }

    let old_phys = pte.addr();
    let mut new_flags = (cur_flags | PageFlags::WRITABLE).without(PageFlags::COW);
    if is_nxe_enabled() {
        new_flags = new_flags | PageFlags::NO_EXECUTE;
    } else {
        new_flags = new_flags.without(PageFlags::NO_EXECUTE);
    }

    if frame::frame_refcount(old_phys) <= 1 {
        pte.set(old_phys, new_flags);
        if pml4_phys == active_pml4() {
            invlpg(page_virt);
        }
        COW_FAULT_COUNT.fetch_add(1, Ordering::Relaxed);
        return Ok(true);
    }

    let new_phys = frame::alloc_frame()?;
    let src_hhdm = match phys_to_virt(old_phys) {
        Ok(v) => v,
        Err(e) => {
            let _ = frame::dealloc_frame(new_phys);
            return Err(e);
        }
    };
    let dst_hhdm = match phys_to_virt(new_phys) {
        Ok(v) => v,
        Err(e) => {
            let _ = frame::dealloc_frame(new_phys);
            return Err(e);
        }
    };
    // SAFETY: `old_phys` is a valid mapped 4 KiB frame and `new_phys` is a freshly
    // allocated, exclusively owned 4 KiB frame; both are accessed via HHDM.
    unsafe {
        core::ptr::copy_nonoverlapping(
            src_hhdm.as_ptr::<u8>(),
            dst_hhdm.as_mut_ptr::<u8>(),
            PAGE_SIZE,
        );
    }
    pte.set(new_phys, new_flags);
    if pml4_phys == active_pml4() {
        invlpg(page_virt);
    }
    let _ = frame::dealloc_frame(old_phys);
    COW_FAULT_COUNT.fetch_add(1, Ordering::Relaxed);
    Ok(true)
}

/// Resolves a Copy-on-Write (`PageFlags::COW`) page at `virt` in the active PML4.
#[inline]
pub fn resolve_cow_fault(virt: VirtAddr) -> Result<bool, MmError> {
    resolve_cow_fault_in(active_pml4(), virt)
}

/// Total number of Copy-on-Write faults resolved since boot.
#[allow(dead_code)]
pub fn cow_fault_count() -> u64 {
    COW_FAULT_COUNT.load(Ordering::Relaxed)
}

/// Clones all lower-half (`0..256`) `PRESENT | USER` 4 KiB mappings from
/// `src_pml4` into a brand-new PML4 using Copy-on-Write (`PageFlags::COW`) and
/// physical frame reference counting, while sharing higher-half (`256..512`)
/// kernel mappings.
pub fn clone_user_pml4(src_pml4: PhysAddr) -> Result<PhysAddr, MmError> {
    let dst_pml4 = create_user_pml4()?;
    if let Err(err) = clone_user_pml4_inner(src_pml4, dst_pml4) {
        let _ = destroy_user_pml4(dst_pml4);
        return Err(err);
    }
    Ok(dst_pml4)
}

fn clone_user_pml4_inner(src_pml4: PhysAddr, dst_pml4: PhysAddr) -> Result<(), MmError> {
    let is_active_src = src_pml4 == active_pml4();

    for i4 in 0..256usize {
        let e4 = {
            let _guard = PAGING_LOCK.lock_irqsave();
            // SAFETY: `PAGING_LOCK` is held and `src_pml4` is a valid PML4.
            unsafe { table_ref(src_pml4)?.entries[i4] }
        };
        if !e4.is_present() || (e4.raw() & PageFlags::USER.bits()) == 0 {
            continue;
        }
        let l3_phys = e4.addr();

        for i3 in 0..512usize {
            let e3 = {
                let _guard = PAGING_LOCK.lock_irqsave();
                // SAFETY: `l3_phys` is a valid PDPT.
                unsafe { table_ref(l3_phys)?.entries[i3] }
            };
            if !e3.is_present() || e3.is_huge() || (e3.raw() & PageFlags::USER.bits()) == 0 {
                continue;
            }
            let l2_phys = e3.addr();

            for i2 in 0..512usize {
                let e2 = {
                    let _guard = PAGING_LOCK.lock_irqsave();
                    // SAFETY: `l2_phys` is a valid PD.
                    unsafe { table_ref(l2_phys)?.entries[i2] }
                };
                if !e2.is_present() || e2.is_huge() || (e2.raw() & PageFlags::USER.bits()) == 0 {
                    continue;
                }
                let l1_phys = e2.addr();

                for i1 in 0..512usize {
                    let vaddr = VirtAddr(
                        ((i4 as u64) << 39)
                            | ((i3 as u64) << 30)
                            | ((i2 as u64) << 21)
                            | ((i1 as u64) << 12),
                    );
                    let child_map_opt = {
                        let _guard = PAGING_LOCK.lock_irqsave();
                        // SAFETY: `l1_phys` is a valid PT under `PAGING_LOCK`.
                        let pt = unsafe { table_mut(l1_phys)? };
                        let pte = &mut pt.entries[i1];
                        if !pte.is_present() || (pte.raw() & PageFlags::USER.bits()) == 0 {
                            None
                        } else {
                            let src_frame = pte.addr();
                            let flags = PageFlags(pte.raw() & !PHYS_ADDR_MASK);
                            if flags.contains(PageFlags::BORROWED_FRAME) {
                                Some((src_frame, flags, false))
                            } else if flags.contains(PageFlags::SHARED_FRAME) {
                                frame::inc_frame_ref(src_frame)?;
                                Some((src_frame, flags, true))
                            } else if flags.contains(PageFlags::WRITABLE)
                                || flags.contains(PageFlags::COW)
                            {
                                let cow_flags =
                                    flags.without(PageFlags::WRITABLE) | PageFlags::COW;
                                pte.set(src_frame, cow_flags);
                                if is_active_src {
                                    invlpg(vaddr);
                                }
                                frame::inc_frame_ref(src_frame)?;
                                Some((src_frame, cow_flags, true))
                            } else {
                                frame::inc_frame_ref(src_frame)?;
                                Some((src_frame, flags, true))
                            }
                        }
                    };

                    if let Some((frame_phys, map_flags, incremented)) = child_map_opt {
                        if let Err(err) = map_page_in(dst_pml4, vaddr, frame_phys, map_flags) {
                            if incremented {
                                let _ = frame::dealloc_frame(frame_phys);
                            }
                            return Err(err);
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

/// Frees all lower-half (`0..256`) `USER` leaf frames, intermediate page tables
/// (`L1..L3`), and the `pml4_phys` frame itself. Never touches higher-half
/// (`256..512`) shared kernel mappings.
pub fn destroy_user_pml4(pml4_phys: PhysAddr) -> Result<usize, MmError> {
    if pml4_phys.as_u64() == 0 || pml4_phys == active_pml4() {
        return Err(MmError::InvalidAddress);
    }

    let mut freed = 0usize;

    for i4 in 0..256usize {
        let e4 = {
            let _guard = PAGING_LOCK.lock_irqsave();
            // SAFETY: `PAGING_LOCK` is held and `pml4_phys` is a valid inactive PML4.
            unsafe { table_ref(pml4_phys)?.entries[i4] }
        };
        if !e4.is_present() {
            continue;
        }
        let l3_phys = e4.addr();

        for i3 in 0..512usize {
            let e3 = {
                let _guard = PAGING_LOCK.lock_irqsave();
                // SAFETY: `l3_phys` is a valid PDPT owned by this user PML4.
                unsafe { table_ref(l3_phys)?.entries[i3] }
            };
            if !e3.is_present() || e3.is_huge() {
                continue;
            }
            let l2_phys = e3.addr();

            for i2 in 0..512usize {
                let e2 = {
                    let _guard = PAGING_LOCK.lock_irqsave();
                    // SAFETY: `l2_phys` is a valid PD owned by this user PML4.
                    unsafe { table_ref(l2_phys)?.entries[i2] }
                };
                if !e2.is_present() || e2.is_huge() {
                    continue;
                }
                let l1_phys = e2.addr();

                for i1 in 0..512usize {
                    let e1 = {
                        let _guard = PAGING_LOCK.lock_irqsave();
                        // SAFETY: `l1_phys` is a valid PT owned by this user PML4.
                        unsafe { table_ref(l1_phys)?.entries[i1] }
                    };
                    if e1.is_present()
                        && (e1.raw() & PageFlags::USER.bits()) != 0
                        && (e1.raw() & PageFlags::BORROWED_FRAME.bits()) == 0
                    {
                        if frame::dealloc_frame(e1.addr()).is_ok() {
                            freed += 1;
                        }
                    }
                }

                if frame::dealloc_frame(l1_phys).is_ok() {
                    freed += 1;
                }
            }

            if frame::dealloc_frame(l2_phys).is_ok() {
                freed += 1;
            }
        }

        if frame::dealloc_frame(l3_phys).is_ok() {
            freed += 1;
        }
    }

    if frame::dealloc_frame(pml4_phys).is_ok() {
        freed += 1;
    }

    Ok(freed)
}

/// Unmaps a single 4 KiB virtual page and returns the previously mapped frame.
pub fn unmap_page(virt: VirtAddr) -> Result<PhysAddr, MmError> {
    if !virt.is_canonical() {
        return Err(MmError::InvalidAddress);
    }
    if !virt.is_page_aligned() {
        return Err(MmError::UnalignedAddress);
    }

    let _guard = PAGING_LOCK.lock_irqsave();
    let l4_phys = active_pml4();

    // SAFETY: `PAGING_LOCK` is held and `l4_phys` is the active PML4.
    let l4 = unsafe { table_ref(l4_phys)? };
    let e4 = l4.entries[virt.l4_index()];
    if !e4.is_present() {
        return Err(MmError::NotMapped);
    }

    // SAFETY: `e4` is present and points to a valid PDPT.
    let l3 = unsafe { table_ref(e4.addr())? };
    let e3 = l3.entries[virt.l3_index()];
    if !e3.is_present() {
        return Err(MmError::NotMapped);
    }
    if e3.is_huge() {
        return Err(MmError::HugePageEncountered);
    }

    // SAFETY: `e3` is present, non-huge, and points to a valid PD.
    let l2 = unsafe { table_ref(e3.addr())? };
    let e2 = l2.entries[virt.l2_index()];
    if !e2.is_present() {
        return Err(MmError::NotMapped);
    }
    if e2.is_huge() {
        return Err(MmError::HugePageEncountered);
    }

    // SAFETY: `e2` is present, non-huge, and points to a valid PT.
    let l1 = unsafe { table_mut(e2.addr())? };
    let pte = &mut l1.entries[virt.l1_index()];
    if !pte.is_present() {
        return Err(MmError::NotMapped);
    }

    let prev = pte.addr();
    pte.clear();
    invlpg(virt);
    Ok(prev)
}

/// Translates a virtual address using the specified 4-level page table `l4_phys`.
pub fn translate_in(l4_phys: PhysAddr, virt: VirtAddr) -> Option<PhysAddr> {
    if !virt.is_canonical() {
        return None;
    }

    let _guard = PAGING_LOCK.lock_irqsave();

    // SAFETY: `PAGING_LOCK` is held and `l4_phys` is a valid PML4.
    let l4 = unsafe { table_ref(l4_phys).ok()? };
    let e4 = l4.entries[virt.l4_index()];
    if !e4.is_present() {
        return None;
    }

    // SAFETY: `e4` is present and points to a valid PDPT.
    let l3 = unsafe { table_ref(e4.addr()).ok()? };
    let e3 = l3.entries[virt.l3_index()];
    if !e3.is_present() {
        return None;
    }
    if e3.is_huge() {
        let base = e3.addr().as_u64() & !0x3FFF_FFFF;
        return Some(PhysAddr(base | (virt.as_u64() & 0x3FFF_FFFF)));
    }

    // SAFETY: `e3` is present, non-huge, and points to a valid PD.
    let l2 = unsafe { table_ref(e3.addr()).ok()? };
    let e2 = l2.entries[virt.l2_index()];
    if !e2.is_present() {
        return None;
    }
    if e2.is_huge() {
        let base = e2.addr().as_u64() & !0x1F_FFFF;
        return Some(PhysAddr(base | (virt.as_u64() & 0x1F_FFFF)));
    }

    // SAFETY: `e2` is present, non-huge, and points to a valid PT.
    let l1 = unsafe { table_ref(e2.addr()).ok()? };
    let e1 = l1.entries[virt.l1_index()];
    if !e1.is_present() {
        return None;
    }

    Some(PhysAddr(e1.addr().as_u64() | (virt.as_u64() & 0xFFF)))
}

/// Translates a virtual address using the active 4-level page tables.
pub fn translate(virt: VirtAddr) -> Option<PhysAddr> {
    translate_in(active_pml4(), virt)
}
