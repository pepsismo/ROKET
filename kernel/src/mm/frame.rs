use core::ptr;

use limine::memmap;

use crate::mm::{MmError, PAGE_SHIFT, PAGE_SIZE, PhysAddr, phys_to_virt};
use crate::sync::spinlock::SpinLock;

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct FrameStats {
    pub total_usable_frames: usize,
    pub free_frames: usize,
    pub used_frames: usize,
    pub bitmap_bytes: usize,
}

struct BitmapFrameAllocator {
    bitmap_ptr: *mut u64,
    refcount_ptr: *mut u16,
    word_count: usize,
    total_frames: usize,
    total_usable_frames: usize,
    free_frames: usize,
    next_word_hint: usize,
}

// SAFETY: `BitmapFrameAllocator` is only accessed while holding `FRAME_ALLOCATOR`
// spinlock, and `bitmap_ptr` / `refcount_ptr` point to permanent HHDM-mapped buffers.
unsafe impl Send for BitmapFrameAllocator {}

impl BitmapFrameAllocator {
    const fn empty() -> Self {
        Self {
            bitmap_ptr: ptr::null_mut(),
            refcount_ptr: ptr::null_mut(),
            word_count: 0,
            total_frames: 0,
            total_usable_frames: 0,
            free_frames: 0,
            next_word_hint: 0,
        }
    }

    fn is_initialized(&self) -> bool {
        !self.bitmap_ptr.is_null() && !self.refcount_ptr.is_null() && self.word_count > 0
    }

    #[inline]
    fn word_slice(&self) -> &[u64] {
        // SAFETY: `bitmap_ptr` is 8-byte aligned (page-aligned) and valid for
        // `word_count` `u64` words inside the HHDM-mapped bitmap region.
        unsafe { core::slice::from_raw_parts(self.bitmap_ptr, self.word_count) }
    }

    #[inline]
    fn word_slice_mut(&mut self) -> &mut [u64] {
        // SAFETY: Exclusive mutable access is guaranteed by `&mut self` under
        // the `FRAME_ALLOCATOR` lock; `bitmap_ptr` is valid for `word_count` words.
        unsafe { core::slice::from_raw_parts_mut(self.bitmap_ptr, self.word_count) }
    }

    #[inline]
    fn refcount_slice(&self) -> &[u16] {
        // SAFETY: `refcount_ptr` is 2-byte aligned (page-aligned) and valid for
        // `total_frames` `u16` entries inside the HHDM-mapped metadata region.
        unsafe { core::slice::from_raw_parts(self.refcount_ptr, self.total_frames) }
    }

    #[inline]
    fn refcount_slice_mut(&mut self) -> &mut [u16] {
        // SAFETY: Exclusive mutable access is guaranteed by `&mut self` under
        // `FRAME_ALLOCATOR`; `refcount_ptr` is valid for `total_frames` entries.
        unsafe { core::slice::from_raw_parts_mut(self.refcount_ptr, self.total_frames) }
    }

    fn set_used(&mut self, frame: usize) {
        if frame >= self.total_frames {
            return;
        }
        let word = frame / 64;
        let bit = frame % 64;
        let words = self.word_slice_mut();
        let mask = 1u64 << bit;
        if (words[word] & mask) == 0 {
            words[word] |= mask;
            self.free_frames = self.free_frames.saturating_sub(1);
        }
    }

    fn set_free(&mut self, frame: usize) {
        if frame == 0 || frame >= self.total_frames {
            return;
        }
        let word = frame / 64;
        let bit = frame % 64;
        let words = self.word_slice_mut();
        let mask = 1u64 << bit;
        if (words[word] & mask) != 0 {
            words[word] &= !mask;
            self.free_frames = self.free_frames.saturating_add(1);
        }
    }

    fn init(&mut self, entries: &[&memmap::Entry]) -> Result<FrameStats, MmError> {
        let mut max_usable_end: u64 = 0;
        for entry in entries {
            if entry.type_ == memmap::MEMMAP_USABLE {
                let end = entry
                    .base
                    .checked_add(entry.length)
                    .ok_or(MmError::InvalidAddress)?;
                if end > max_usable_end {
                    max_usable_end = end;
                }
            }
        }

        let total_frames = ((max_usable_end as usize) + PAGE_SIZE - 1) / PAGE_SIZE;
        if total_frames <= 1 {
            return Err(MmError::OutOfMemory);
        }

        let word_count = total_frames.div_ceil(64);
        let bitmap_bytes = word_count
            .checked_mul(core::mem::size_of::<u64>())
            .ok_or(MmError::OutOfMemory)?;
        let bitmap_pages = bitmap_bytes.div_ceil(PAGE_SIZE);
        let refcount_bytes = total_frames
            .checked_mul(core::mem::size_of::<u16>())
            .ok_or(MmError::OutOfMemory)?;
        let refcount_pages = refcount_bytes.div_ceil(PAGE_SIZE);
        let meta_pages = bitmap_pages
            .checked_add(refcount_pages)
            .ok_or(MmError::OutOfMemory)?;
        let meta_alloc_bytes = (meta_pages * PAGE_SIZE) as u64;

        // Locate a usable region above frame 0 large enough for bitmap + refcounts.
        let mut bitmap_phys: Option<PhysAddr> = None;
        for entry in entries {
            if entry.type_ != memmap::MEMMAP_USABLE {
                continue;
            }
            let raw_start = entry.base.max(PAGE_SIZE as u64);
            let aligned_start = PhysAddr(raw_start)
                .align_up()
                .ok_or(MmError::InvalidAddress)?
                .as_u64();
            let region_end = entry
                .base
                .checked_add(entry.length)
                .ok_or(MmError::InvalidAddress)?;
            if aligned_start < region_end && (region_end - aligned_start) >= meta_alloc_bytes {
                bitmap_phys = Some(PhysAddr(aligned_start));
                break;
            }
        }

        let bitmap_phys = bitmap_phys.ok_or(MmError::OutOfMemory)?;
        let bitmap_virt = phys_to_virt(bitmap_phys)?;
        let refcount_phys = PhysAddr(bitmap_phys.as_u64() + (bitmap_pages * PAGE_SIZE) as u64);
        let refcount_virt = phys_to_virt(refcount_phys)?;

        self.bitmap_ptr = bitmap_virt.as_mut_ptr::<u64>();
        self.refcount_ptr = refcount_virt.as_mut_ptr::<u16>();
        self.word_count = word_count;
        self.total_frames = total_frames;
        self.total_usable_frames = 0;
        self.free_frames = 0;
        self.next_word_hint = 0;

        // Mark all frames as used by default (1 = used, 0 = free) and zero refcounts.
        for word in self.word_slice_mut() {
            *word = u64::MAX;
        }
        for rc in self.refcount_slice_mut() {
            *rc = 0;
        }

        // Release only full 4 KiB frames strictly inside MEMMAP_USABLE regions (skip frame 0).
        for entry in entries {
            if entry.type_ != memmap::MEMMAP_USABLE {
                continue;
            }
            let start = PhysAddr(entry.base.max(PAGE_SIZE as u64))
                .align_up()
                .ok_or(MmError::InvalidAddress)?
                .as_u64();
            let end = PhysAddr(
                entry
                    .base
                    .checked_add(entry.length)
                    .ok_or(MmError::InvalidAddress)?,
            )
            .align_down()
            .as_u64();

            if start >= end {
                continue;
            }

            let first_frame = (start >> PAGE_SHIFT) as usize;
            let last_frame = (end >> PAGE_SHIFT) as usize;
            for frame in first_frame..last_frame {
                self.set_free(frame);
            }
        }

        self.total_usable_frames = self.free_frames;

        // Reserve the frames occupied by the bitmap and refcount arrays.
        let meta_first_frame = (bitmap_phys.as_u64() >> PAGE_SHIFT) as usize;
        for frame in meta_first_frame..(meta_first_frame + meta_pages) {
            self.set_used(frame);
        }

        Ok(self.stats())
    }

    fn alloc_frame(&mut self) -> Result<PhysAddr, MmError> {
        if !self.is_initialized() {
            return Err(MmError::NotInitialized);
        }
        if self.free_frames == 0 {
            return Err(MmError::OutOfMemory);
        }

        let word_count = self.word_count;
        let start_word = self.next_word_hint % word_count;

        for offset in 0..word_count {
            let word_idx = (start_word + offset) % word_count;
            let word_val = self.word_slice()[word_idx];
            if word_val == u64::MAX {
                continue;
            }

            let free_bit = (!word_val).trailing_zeros() as usize;
            let frame_idx = word_idx * 64 + free_bit;
            if frame_idx >= self.total_frames {
                continue;
            }

            self.word_slice_mut()[word_idx] |= 1u64 << free_bit;
            self.refcount_slice_mut()[frame_idx] = 1;
            self.free_frames = self.free_frames.saturating_sub(1);
            self.next_word_hint = word_idx;

            return Ok(PhysAddr((frame_idx as u64) << PAGE_SHIFT));
        }

        Err(MmError::OutOfMemory)
    }

    fn inc_ref(&mut self, frame: PhysAddr) -> Result<u16, MmError> {
        if !self.is_initialized() {
            return Err(MmError::NotInitialized);
        }
        if !frame.is_page_aligned() {
            return Err(MmError::UnalignedAddress);
        }
        let frame_idx = (frame.as_u64() >> PAGE_SHIFT) as usize;
        if frame_idx == 0 || frame_idx >= self.total_frames {
            return Err(MmError::InvalidAddress);
        }
        let word_idx = frame_idx / 64;
        let bit = frame_idx % 64;
        if (self.word_slice()[word_idx] & (1u64 << bit)) == 0 {
            return Err(MmError::InvalidAddress);
        }
        let rcs = self.refcount_slice_mut();
        let cur = rcs[frame_idx];
        if cur == 0 {
            return Err(MmError::InvalidAddress);
        }
        let next = cur.checked_add(1).ok_or(MmError::OutOfMemory)?;
        rcs[frame_idx] = next;
        Ok(next)
    }

    fn refcount(&self, frame: PhysAddr) -> u16 {
        if !self.is_initialized() || !frame.is_page_aligned() {
            return 0;
        }
        let frame_idx = (frame.as_u64() >> PAGE_SHIFT) as usize;
        if frame_idx == 0 || frame_idx >= self.total_frames {
            return 0;
        }
        self.refcount_slice()[frame_idx]
    }

    fn dealloc_frame(&mut self, frame: PhysAddr) -> Result<(), MmError> {
        if !self.is_initialized() {
            return Err(MmError::NotInitialized);
        }
        if !frame.is_page_aligned() {
            return Err(MmError::UnalignedAddress);
        }
        let frame_idx = (frame.as_u64() >> PAGE_SHIFT) as usize;
        if frame_idx == 0 || frame_idx >= self.total_frames {
            return Err(MmError::InvalidAddress);
        }

        let word_idx = frame_idx / 64;
        let bit = frame_idx % 64;
        let mask = 1u64 << bit;
        if (self.word_slice()[word_idx] & mask) == 0 {
            return Err(MmError::DoubleFree);
        }
        let cur_rc = self.refcount_slice()[frame_idx];
        if cur_rc > 1 {
            self.refcount_slice_mut()[frame_idx] = cur_rc - 1;
            return Ok(());
        }
        self.refcount_slice_mut()[frame_idx] = 0;
        self.word_slice_mut()[word_idx] &= !mask;
        self.free_frames = self.free_frames.saturating_add(1);
        if word_idx < self.next_word_hint {
            self.next_word_hint = word_idx;
        }
        Ok(())
    }

    fn stats(&self) -> FrameStats {
        FrameStats {
            total_usable_frames: self.total_usable_frames,
            free_frames: self.free_frames,
            used_frames: self.total_usable_frames.saturating_sub(self.free_frames),
            bitmap_bytes: self.word_count * core::mem::size_of::<u64>(),
        }
    }
}

static FRAME_ALLOCATOR: SpinLock<BitmapFrameAllocator> =
    SpinLock::new(BitmapFrameAllocator::empty());

/// Initializes the global physical frame allocator from Limine's memory map.
pub fn init(entries: &[&memmap::Entry]) -> Result<FrameStats, MmError> {
    FRAME_ALLOCATOR.lock_irqsave().init(entries)
}

/// Allocates a single 4 KiB physical frame.
pub fn alloc_frame() -> Result<PhysAddr, MmError> {
    FRAME_ALLOCATOR.lock_irqsave().alloc_frame()
}

/// Allocates a single 4 KiB physical frame and zeroes its contents via HHDM.
pub fn alloc_zeroed_frame() -> Result<PhysAddr, MmError> {
    let phys = alloc_frame()?;
    let virt = phys_to_virt(phys)?;
    // SAFETY: `phys` was freshly allocated by the frame allocator, so we have
    // exclusive ownership of this 4 KiB page via its HHDM virtual address.
    unsafe {
        ptr::write_bytes(virt.as_mut_ptr::<u8>(), 0, PAGE_SIZE);
    }
    Ok(phys)
}

/// Releases a previously allocated 4 KiB physical frame (or decrements its CoW refcount).
pub fn dealloc_frame(frame: PhysAddr) -> Result<(), MmError> {
    FRAME_ALLOCATOR.lock_irqsave().dealloc_frame(frame)
}

/// Increments the reference count of an allocated physical frame (used by CoW `fork()`).
pub fn inc_frame_ref(frame: PhysAddr) -> Result<u16, MmError> {
    FRAME_ALLOCATOR.lock_irqsave().inc_ref(frame)
}

/// Queries the current reference count of `frame` (`0` if unallocated or out of range).
pub fn frame_refcount(frame: PhysAddr) -> u16 {
    FRAME_ALLOCATOR.lock_irqsave().refcount(frame)
}

/// Returns current physical frame allocator statistics.
pub fn stats() -> FrameStats {
    FRAME_ALLOCATOR.lock_irqsave().stats()
}
