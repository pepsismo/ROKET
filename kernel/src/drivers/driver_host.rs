use alloc::alloc::{Layout, alloc, dealloc};
use alloc::vec::Vec;
use core::fmt::Write;
use core::ptr;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::arch::x86_64::idt;
use crate::drivers::{firmware, pci, serial};
use crate::mm::paging::{self, PageFlags};
use crate::mm::{PAGE_MASK, PAGE_SIZE, PhysAddr, VirtAddr, frame, phys_to_virt};
use crate::sync::spinlock::SpinLock;

const DRIVER_HOST_MMIO_BASE: u64 = 0xFFFF_A900_0000_0000;
static NEXT_DRIVER_MMIO_VIRT: AtomicU64 = AtomicU64::new(DRIVER_HOST_MMIO_BASE);

const MAX_IRQ_SLOTS: usize = 16;

#[derive(Clone, Copy)]
struct IrqSlot {
    irq: u32,
    handler: extern "C" fn(i32, *mut core::ffi::c_void) -> i32,
    dev_id: *mut core::ffi::c_void,
}

// SAFETY: Slots are guarded by `IRQ_SLOTS` spinlock.
unsafe impl Send for IrqSlot {}

static IRQ_SLOTS: SpinLock<[Option<IrqSlot>; MAX_IRQ_SLOTS]> = SpinLock::new([None; MAX_IRQ_SLOTS]);

struct KernelDriverHost;

static KERNEL_DRIVER_HOST: KernelDriverHost = KernelDriverHost;

impl roket_linuxkpi::DriverHost for KernelDriverHost {
    fn alloc_bytes(&self, size: usize, align: usize) -> *mut u8 {
        if size == 0 {
            return ptr::null_mut();
        }
        let Ok(layout) = Layout::from_size_align(size, align.max(16)) else {
            return ptr::null_mut();
        };
        // SAFETY: `layout` has non-zero size and valid power-of-two alignment.
        unsafe { alloc(layout) }
    }

    fn dealloc_bytes(&self, ptr: *mut u8, size: usize, align: usize) {
        if ptr.is_null() || size == 0 {
            return;
        }
        if let Ok(layout) = Layout::from_size_align(size, align.max(16)) {
            // SAFETY: Caller passes pointer originally returned by `alloc_bytes` with matching layout.
            unsafe { dealloc(ptr, layout) };
        }
    }

    fn alloc_dma_pages(&self, page_count: usize) -> Option<(usize, u64)> {
        if page_count == 0 {
            return None;
        }
        if page_count == 1 {
            let phys = frame::alloc_frame().ok()?;
            let virt = phys_to_virt(phys).ok()?;
            // SAFETY: Newly allocated 4 KiB frame mapped via HHDM.
            unsafe {
                ptr::write_bytes(virt.as_mut_ptr::<u8>(), 0, PAGE_SIZE);
            }
            return Some((virt.as_u64() as usize, phys.as_u64()));
        }
        // Best-effort contiguous allocation for small DMA buffers.
        let mut frames = Vec::with_capacity(page_count);
        for _ in 0..page_count {
            match frame::alloc_frame() {
                Ok(p) => frames.push(p),
                Err(_) => {
                    for f in frames {
                        let _ = frame::dealloc_frame(f);
                    }
                    return None;
                }
            }
        }
        frames.sort_unstable_by_key(|p| p.as_u64());
        let base = frames[0].as_u64();
        let contiguous = frames
            .iter()
            .enumerate()
            .all(|(i, p)| p.as_u64() == base + (i as u64) * PAGE_SIZE as u64);
        if !contiguous {
            for f in frames {
                let _ = frame::dealloc_frame(f);
            }
            return None;
        }
        let virt = phys_to_virt(PhysAddr(base)).ok()?;
        // SAFETY: Contiguous owned frames mapped via HHDM.
        unsafe {
            ptr::write_bytes(virt.as_mut_ptr::<u8>(), 0, page_count * PAGE_SIZE);
        }
        Some((virt.as_u64() as usize, base))
    }

    fn free_dma_pages(&self, phys: u64, page_count: usize) {
        if phys == 0 || page_count == 0 {
            return;
        }
        for i in 0..page_count {
            let _ = frame::dealloc_frame(PhysAddr(phys + (i as u64) * PAGE_SIZE as u64));
        }
    }

    fn map_mmio(&self, phys: u64, len: usize) -> Option<usize> {
        if phys == 0 || len == 0 {
            return None;
        }
        let page_phys = phys & !PAGE_MASK;
        let offset = phys - page_phys;
        let total = offset.checked_add(len as u64)?;
        let pages = ((total + PAGE_MASK) & !PAGE_MASK) / PAGE_SIZE as u64;
        let virt_base =
            NEXT_DRIVER_MMIO_VIRT.fetch_add(pages * PAGE_SIZE as u64, Ordering::Relaxed);
        let flags = PageFlags::PRESENT
            | PageFlags::WRITABLE
            | PageFlags::WRITE_THROUGH
            | PageFlags::NO_CACHE
            | PageFlags::NO_EXECUTE;
        for i in 0..pages {
            paging::map_page(
                VirtAddr(virt_base + i * PAGE_SIZE as u64),
                PhysAddr(page_phys + i * PAGE_SIZE as u64),
                flags,
            )
            .ok()?;
        }
        Some((virt_base + offset) as usize)
    }

    fn unmap_mmio(&self, _virt: usize, _len: usize) {
        // MMIO virtual window is bump-allocated and kept mapped for driver lifetime.
    }

    fn pci_enumerate(&self) -> Vec<roket_linuxkpi::PciDeviceDesc> {
        pci::enumerate_all()
            .into_iter()
            .map(|d| roket_linuxkpi::PciDeviceDesc {
                bus: d.addr.bus,
                device: d.addr.device,
                function: d.addr.function,
                vendor_id: d.vendor_id,
                device_id: d.device_id,
                class_code: d.class_code,
                subclass: d.subclass,
                prog_if: pci::read_u8(d.addr, 0x09),
                irq_line: pci::read_u8(d.addr, 0x3C),
            })
            .collect()
    }

    fn pci_read_cfg_u8(&self, bus: u8, dev: u8, func: u8, offset: u8) -> u8 {
        pci::read_u8(
            pci::PciAddress {
                bus,
                device: dev,
                function: func,
            },
            offset,
        )
    }

    fn pci_read_cfg_u16(&self, bus: u8, dev: u8, func: u8, offset: u8) -> u16 {
        pci::read_u16(
            pci::PciAddress {
                bus,
                device: dev,
                function: func,
            },
            offset,
        )
    }

    fn pci_read_cfg_u32(&self, bus: u8, dev: u8, func: u8, offset: u8) -> u32 {
        pci::read_u32(
            pci::PciAddress {
                bus,
                device: dev,
                function: func,
            },
            offset,
        )
    }

    fn pci_write_cfg_u8(&self, bus: u8, dev: u8, func: u8, offset: u8, val: u8) {
        pci::write_u8(
            pci::PciAddress {
                bus,
                device: dev,
                function: func,
            },
            offset,
            val,
        );
    }

    fn pci_write_cfg_u16(&self, bus: u8, dev: u8, func: u8, offset: u8, val: u16) {
        pci::write_u16(
            pci::PciAddress {
                bus,
                device: dev,
                function: func,
            },
            offset,
            val,
        );
    }

    fn pci_write_cfg_u32(&self, bus: u8, dev: u8, func: u8, offset: u8, val: u32) {
        pci::write_u32(
            pci::PciAddress {
                bus,
                device: dev,
                function: func,
            },
            offset,
            val,
        );
    }

    fn pci_enable_bus_master(&self, bus: u8, dev: u8, func: u8) {
        pci::enable_bus_master(pci::PciAddress {
            bus,
            device: dev,
            function: func,
        });
    }

    fn pci_read_bar(&self, bus: u8, dev: u8, func: u8, bar_index: u8) -> Option<(u64, u64)> {
        pci::read_bar_info(
            pci::PciAddress {
                bus,
                device: dev,
                function: func,
            },
            bar_index,
        )
    }

    fn irq_save_disable(&self) -> u64 {
        let rflags: u64;
        // SAFETY: Reading RFLAGS and clearing IF in CPL0.
        unsafe {
            core::arch::asm!("pushfq; pop {}; cli", out(reg) rflags, options(nomem, preserves_flags));
        }
        rflags
    }

    fn irq_restore(&self, flags: u64) {
        if (flags & 0x200) != 0 {
            // SAFETY: Restoring IF flag in CPL0.
            unsafe {
                core::arch::asm!("sti", options(nomem, nostack));
            }
        }
    }

    fn monotonic_ms(&self) -> u64 {
        idt::timer_ticks().saturating_mul(10)
    }

    fn busy_wait_us(&self, us: u64) {
        let iters = us.saturating_mul(200).min(2_000_000);
        for _ in 0..iters {
            core::hint::spin_loop();
        }
    }

    fn register_irq(
        &self,
        irq: u32,
        handler: extern "C" fn(i32, *mut core::ffi::c_void) -> i32,
        dev_id: *mut core::ffi::c_void,
    ) -> i32 {
        let mut slots = IRQ_SLOTS.lock_irqsave();
        for slot in slots.iter_mut() {
            if slot.is_none() {
                *slot = Some(IrqSlot {
                    irq,
                    handler,
                    dev_id,
                });
                return 0;
            }
        }
        -12 // -ENOMEM
    }

    fn unregister_irq(&self, irq: u32, dev_id: *mut core::ffi::c_void) {
        let mut slots = IRQ_SLOTS.lock_irqsave();
        for slot in slots.iter_mut() {
            if let Some(s) = slot {
                if s.irq == irq && s.dev_id == dev_id {
                    *slot = None;
                }
            }
        }
    }

    fn load_firmware(&self, name: &str) -> Option<Vec<u8>> {
        firmware::request_firmware(name).ok()
    }

    fn log_str(&self, s: &str) {
        let _ = serial::COM1.lock_irqsave().write_str(s);
    }
}

/// Dispatches a hardware IRQ number to any registered LinuxKPI handlers.
#[allow(dead_code)]
pub fn dispatch_irq(irq: u32) -> bool {
    let mut matched = None;
    {
        let slots = IRQ_SLOTS.lock_irqsave();
        for s in slots.iter().flatten() {
            if s.irq == irq {
                matched = Some((s.handler, s.dev_id));
                break;
            }
        }
    }
    if let Some((handler, dev_id)) = matched {
        handler(irq as i32, dev_id) != 0
    } else {
        false
    }
}

/// Initializes the LinuxKPI compatibility shim and runs built-in C drivers.
pub fn init_linuxkpi() -> i32 {
    roket_linuxkpi::init(&KERNEL_DRIVER_HOST);
    roket_linuxkpi::run_builtin_drivers()
}
