use core::alloc::{GlobalAlloc, Layout};
use core::ptr::{self, NonNull};

use crate::mm::frame;
use crate::mm::paging::{self, PageFlags};
use crate::mm::{MmError, PAGE_SIZE, VirtAddr};
use crate::sync::spinlock::SpinLock;

/// Dedicated higher-half virtual region for the kernel heap (L4 index 352).
pub const HEAP_START: u64 = 0xFFFF_B000_0000_0000;
/// Initial kernel heap size: 4 MiB (1024 x 4 KiB pages).
pub const HEAP_SIZE: usize = 4 * 1024 * 1024;
/// Maximum dynamic kernel heap size: 64 MiB (shared via PML4[352] across all CR3s).
pub const HEAP_MAX_SIZE: usize = 64 * 1024 * 1024;
/// Minimum dynamic growth increment: 256 KiB (64 x 4 KiB pages).
const HEAP_GROW_MIN: usize = 256 * 1024;

const MIN_ALIGN: usize = 16;
const MIN_BLOCK_SIZE: usize = 16;

#[repr(C)]
struct FreeBlock {
    size: usize,
    next: Option<NonNull<FreeBlock>>,
}

const _: () = assert!(core::mem::size_of::<FreeBlock>() <= MIN_BLOCK_SIZE);
const _: () = assert!(core::mem::align_of::<FreeBlock>() <= MIN_ALIGN);

#[inline]
const fn align_up(value: usize, align: usize) -> Option<usize> {
    match value.checked_add(align - 1) {
        Some(v) => Some(v & !(align - 1)),
        None => None,
    }
}

struct LinkedListHeap {
    head: Option<NonNull<FreeBlock>>,
    mapped_end: usize,
    total_bytes: usize,
    used_bytes: usize,
}

// SAFETY: `LinkedListHeap` is only accessed through `SpinLock<LinkedListHeap>`.
unsafe impl Send for LinkedListHeap {}

impl LinkedListHeap {
    const fn empty() -> Self {
        Self {
            head: None,
            mapped_end: 0,
            total_bytes: 0,
            used_bytes: 0,
        }
    }

    /// Initializes the heap over a mapped, 16-byte-aligned `[start, start + size)` region.
    ///
    /// # Safety
    /// Caller must guarantee `[start, start + size)` is exclusively owned,
    /// mapped writable, and valid for the lifetime of the kernel.
    unsafe fn init(&mut self, start: usize, size: usize) -> Result<(), MmError> {
        if start == 0 || (start % MIN_ALIGN) != 0 || size < MIN_BLOCK_SIZE || (size % MIN_ALIGN) != 0
        {
            return Err(MmError::UnalignedAddress);
        }
        let block_ptr = start as *mut FreeBlock;
        // SAFETY: `start` is 16-byte aligned and backed by writable heap pages.
        unsafe {
            ptr::write(
                block_ptr,
                FreeBlock {
                    size,
                    next: None,
                },
            );
        }
        self.head = NonNull::new(block_ptr);
        self.mapped_end = start + size;
        self.total_bytes = size;
        self.used_bytes = 0;
        Ok(())
    }

    /// Expands the mapped kernel heap by at least `min_extra` bytes (up to `HEAP_MAX_SIZE`),
    /// mapping fresh `PRESENT | WRITABLE | NO_EXECUTE` 4 KiB frames under the shared
    /// higher-half `PML4[352]` PDPT and coalescing the new span into the free list.
    fn grow(&mut self, min_extra: usize) -> bool {
        if self.mapped_end == 0 || self.total_bytes >= HEAP_MAX_SIZE {
            return false;
        }
        let remaining_cap = HEAP_MAX_SIZE - self.total_bytes;
        let Some(raw_grow) = align_up(min_extra.max(HEAP_GROW_MIN), PAGE_SIZE) else {
            return false;
        };
        let grow_bytes = if raw_grow > remaining_cap {
            if remaining_cap >= min_extra && (remaining_cap % PAGE_SIZE) == 0 {
                remaining_cap
            } else {
                return false;
            }
        } else {
            raw_grow
        };
        if grow_bytes == 0 {
            return false;
        }

        let region_start = self.mapped_end;
        let page_count = grow_bytes / PAGE_SIZE;
        let flags = PageFlags::PRESENT | PageFlags::WRITABLE | PageFlags::NO_EXECUTE;

        for i in 0..page_count {
            let virt = VirtAddr((region_start + i * PAGE_SIZE) as u64);
            let Ok(phys) = frame::alloc_zeroed_frame() else {
                for j in 0..i {
                    let rv = VirtAddr((region_start + j * PAGE_SIZE) as u64);
                    if let Ok(rp) = paging::unmap_page(rv) {
                        let _ = frame::dealloc_frame(rp);
                    }
                }
                return false;
            };
            if paging::map_page(virt, phys, flags).is_err() {
                let _ = frame::dealloc_frame(phys);
                for j in 0..i {
                    let rv = VirtAddr((region_start + j * PAGE_SIZE) as u64);
                    if let Ok(rp) = paging::unmap_page(rv) {
                        let _ = frame::dealloc_frame(rp);
                    }
                }
                return false;
            }
        }

        let Ok(region_layout) = Layout::from_size_align(grow_bytes, MIN_ALIGN) else {
            return false;
        };
        self.mapped_end = region_start + grow_bytes;
        self.total_bytes += grow_bytes;
        // Temporarily credit `grow_bytes` to `used_bytes` so `self.dealloc` subtracts
        // it back to the exact active `used_bytes` while coalescing with the tail block.
        self.used_bytes = self.used_bytes.saturating_add(grow_bytes);
        // SAFETY: `[region_start, region_start + grow_bytes)` was just mapped writable,
        // is 16-byte aligned, and is exclusively owned by `LinkedListHeap`.
        unsafe {
            self.dealloc(region_start as *mut u8, region_layout);
        }
        true
    }

    fn alloc(&mut self, layout: Layout) -> *mut u8 {
        let p = self.try_alloc_from_freelist(layout);
        if !p.is_null() {
            return p;
        }
        let alloc_align = layout.align().max(MIN_ALIGN);
        let Some(alloc_size) = align_up(layout.size().max(MIN_BLOCK_SIZE), MIN_ALIGN) else {
            return ptr::null_mut();
        };
        let Some(needed) = alloc_size.checked_add(alloc_align) else {
            return ptr::null_mut();
        };
        if self.grow(needed) {
            return self.try_alloc_from_freelist(layout);
        }
        ptr::null_mut()
    }

    fn try_alloc_from_freelist(&mut self, layout: Layout) -> *mut u8 {
        let alloc_align = layout.align().max(MIN_ALIGN);
        let Some(alloc_size) = align_up(layout.size().max(MIN_BLOCK_SIZE), MIN_ALIGN) else {
            return ptr::null_mut();
        };

        let mut prev: Option<NonNull<FreeBlock>> = None;
        let mut current = self.head;

        while let Some(mut node_nn) = current {
            // SAFETY: Every node on the free list is a valid, aligned `FreeBlock`
            // inside the mapped kernel heap region, exclusively accessed under lock.
            let (block_start, block_size, next) = unsafe {
                let node = node_nn.as_ref();
                (node_nn.as_ptr() as usize, node.size, node.next)
            };
            let block_end = block_start + block_size;

            let Some(aligned_start) = align_up(block_start, alloc_align) else {
                prev = Some(node_nn);
                current = next;
                continue;
            };
            let Some(alloc_end) = aligned_start.checked_add(alloc_size) else {
                prev = Some(node_nn);
                current = next;
                continue;
            };

            if alloc_end <= block_end {
                let prefix_size = aligned_start - block_start;
                let suffix_size = block_end - alloc_end;

                // Create optional suffix block if leftover space exists at the end.
                let suffix_nn = if suffix_size >= MIN_BLOCK_SIZE {
                    let suffix_ptr = alloc_end as *mut FreeBlock;
                    // SAFETY: `alloc_end` is 16-byte aligned and `[alloc_end, block_end)`
                    // lies within the free block.
                    unsafe {
                        ptr::write(
                            suffix_ptr,
                            FreeBlock {
                                size: suffix_size,
                                next,
                            },
                        );
                    }
                    NonNull::new(suffix_ptr)
                } else {
                    next
                };

                if prefix_size >= MIN_BLOCK_SIZE {
                    // Shrink current block to the prefix and link to suffix/next.
                    // SAFETY: `node_nn` is valid and exclusively held under lock.
                    unsafe {
                        let node = node_nn.as_mut();
                        node.size = prefix_size;
                        node.next = suffix_nn;
                    }
                } else {
                    // Replace current node in the list with suffix/next.
                    match prev {
                        Some(mut prev_nn) => {
                            // SAFETY: `prev_nn` is a valid free-list node under lock.
                            unsafe {
                                prev_nn.as_mut().next = suffix_nn;
                            }
                        }
                        None => {
                            self.head = suffix_nn;
                        }
                    }
                }

                self.used_bytes = self.used_bytes.saturating_add(alloc_size);
                return aligned_start as *mut u8;
            }

            prev = Some(node_nn);
            current = next;
        }

        ptr::null_mut()
    }

    /// Inserts a freed block back into the address-ordered free list and
    /// coalesces with adjacent free blocks.
    ///
    /// # Safety
    /// `ptr` must have been returned by `self.alloc(layout)` and not yet freed.
    unsafe fn dealloc(&mut self, ptr: *mut u8, layout: Layout) {
        if ptr.is_null() {
            return;
        }
        let Some(freed_size) = align_up(layout.size().max(MIN_BLOCK_SIZE), MIN_ALIGN) else {
            return;
        };
        let freed_addr = ptr as usize;

        let mut prev: Option<NonNull<FreeBlock>> = None;
        let mut current = self.head;

        while let Some(node_nn) = current {
            if (node_nn.as_ptr() as usize) > freed_addr {
                break;
            }
            prev = Some(node_nn);
            // SAFETY: `node_nn` is a valid free-list node under lock.
            current = unsafe { node_nn.as_ref().next };
        }

        let new_ptr = freed_addr as *mut FreeBlock;
        // SAFETY: `freed_addr` is 16-byte aligned and holds at least `MIN_BLOCK_SIZE` bytes.
        unsafe {
            ptr::write(
                new_ptr,
                FreeBlock {
                    size: freed_size,
                    next: current,
                },
            );
        }
        let mut new_nn = match NonNull::new(new_ptr) {
            Some(nn) => nn,
            None => return,
        };

        // Coalesce with next block if immediately adjacent.
        if let Some(next_nn) = current {
            let next_addr = next_nn.as_ptr() as usize;
            if freed_addr + freed_size == next_addr {
                // SAFETY: Both `new_nn` and `next_nn` are valid, adjacent free blocks.
                unsafe {
                    let next_ref = next_nn.as_ref();
                    new_nn.as_mut().size += next_ref.size;
                    new_nn.as_mut().next = next_ref.next;
                }
            }
        }

        // Link from previous block and coalesce if immediately adjacent.
        match prev {
            Some(mut prev_nn) => {
                // SAFETY: `prev_nn` and `new_nn` are valid free-list nodes under lock.
                unsafe {
                    let prev_ref = prev_nn.as_mut();
                    let prev_end = (prev_nn.as_ptr() as usize) + prev_ref.size;
                    if prev_end == freed_addr {
                        let new_ref = new_nn.as_ref();
                        prev_ref.size += new_ref.size;
                        prev_ref.next = new_ref.next;
                    } else {
                        prev_ref.next = Some(new_nn);
                    }
                }
            }
            None => {
                self.head = Some(new_nn);
            }
        }

        self.used_bytes = self.used_bytes.saturating_sub(freed_size);
    }
}

pub struct LockedKernelHeap(SpinLock<LinkedListHeap>);

impl LockedKernelHeap {
    pub const fn new() -> Self {
        Self(SpinLock::new(LinkedListHeap::empty()))
    }
}

// SAFETY: `LockedKernelHeap` serializes all allocations and deallocations via
// IRQ-safe `SpinLock`, obeys layout alignment/size invariants, and returns null on OOM.
unsafe impl GlobalAlloc for LockedKernelHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.0.lock_irqsave().alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: Caller upholds `GlobalAlloc::dealloc` contract.
        unsafe {
            self.0.lock_irqsave().dealloc(ptr, layout);
        }
    }
}

#[global_allocator]
static KERNEL_HEAP: LockedKernelHeap = LockedKernelHeap::new();

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct HeapStats {
    pub total_bytes: usize,
    pub used_bytes: usize,
    pub free_bytes: usize,
}

/// Maps `HEAP_SIZE` bytes at `HEAP_START` (`PRESENT | WRITABLE | NO_EXECUTE`)
/// and initializes the global kernel heap allocator.
pub fn init() -> Result<HeapStats, MmError> {
    let page_count = HEAP_SIZE / PAGE_SIZE;
    let flags = PageFlags::PRESENT | PageFlags::WRITABLE | PageFlags::NO_EXECUTE;

    for i in 0..page_count {
        let virt = VirtAddr(HEAP_START + (i * PAGE_SIZE) as u64);
        let phys = frame::alloc_zeroed_frame()?;
        paging::map_page(virt, phys, flags)?;
    }

    let mut heap = KERNEL_HEAP.0.lock_irqsave();
    // SAFETY: `[HEAP_START, HEAP_START + HEAP_SIZE)` was just mapped writable
    // and exclusively belongs to `KERNEL_HEAP`.
    unsafe {
        heap.init(HEAP_START as usize, HEAP_SIZE)?;
    }

    Ok(HeapStats {
        total_bytes: heap.total_bytes,
        used_bytes: heap.used_bytes,
        free_bytes: heap.total_bytes.saturating_sub(heap.used_bytes),
    })
}

pub fn stats() -> HeapStats {
    let heap = KERNEL_HEAP.0.lock_irqsave();
    HeapStats {
        total_bytes: heap.total_bytes,
        used_bytes: heap.used_bytes,
        free_bytes: heap.total_bytes.saturating_sub(heap.used_bytes),
    }
}
