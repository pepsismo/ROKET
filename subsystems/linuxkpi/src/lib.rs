#![no_std]

extern crate alloc;

use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

pub mod firmware;
pub mod irq;
pub mod memory;
pub mod pci;
pub mod printk;
pub mod sync;
pub mod time;
pub mod workqueue;

/// ABI-neutral PCI function descriptor passed by the kernel `DriverHost`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PciDeviceDesc {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub vendor_id: u16,
    pub device_id: u16,
    pub class_code: u8,
    pub subclass: u8,
    pub prog_if: u8,
    pub irq_line: u8,
}

/// ABI-neutral host interface implemented by `kernel/src/drivers/driver_host.rs`.
pub trait DriverHost: Sync {
    fn alloc_bytes(&self, size: usize, align: usize) -> *mut u8;
    fn dealloc_bytes(&self, ptr: *mut u8, size: usize, align: usize);
    fn alloc_dma_pages(&self, page_count: usize) -> Option<(usize, u64)>;
    fn free_dma_pages(&self, phys: u64, page_count: usize);
    fn map_mmio(&self, phys: u64, len: usize) -> Option<usize>;
    fn unmap_mmio(&self, virt: usize, len: usize);

    fn pci_enumerate(&self) -> Vec<PciDeviceDesc>;
    fn pci_read_cfg_u8(&self, bus: u8, dev: u8, func: u8, offset: u8) -> u8;
    fn pci_read_cfg_u16(&self, bus: u8, dev: u8, func: u8, offset: u8) -> u16;
    fn pci_read_cfg_u32(&self, bus: u8, dev: u8, func: u8, offset: u8) -> u32;
    fn pci_write_cfg_u8(&self, bus: u8, dev: u8, func: u8, offset: u8, val: u8);
    fn pci_write_cfg_u16(&self, bus: u8, dev: u8, func: u8, offset: u8, val: u16);
    fn pci_write_cfg_u32(&self, bus: u8, dev: u8, func: u8, offset: u8, val: u32);
    fn pci_enable_bus_master(&self, bus: u8, dev: u8, func: u8);
    fn pci_read_bar(&self, bus: u8, dev: u8, func: u8, bar_index: u8) -> Option<(u64, u64)>;

    fn irq_save_disable(&self) -> u64;
    fn irq_restore(&self, flags: u64);

    fn monotonic_ms(&self) -> u64;
    fn busy_wait_us(&self, us: u64);

    fn register_irq(
        &self,
        irq: u32,
        handler: extern "C" fn(i32, *mut c_void) -> i32,
        dev_id: *mut c_void,
    ) -> i32;
    fn unregister_irq(&self, irq: u32, dev_id: *mut c_void);

    fn load_firmware(&self, name: &str) -> Option<Vec<u8>>;
    fn log_str(&self, s: &str);
}

// Store a fat pointer split into data + vtable words for lock-free `#![no_std]` access.
static HOST_PTR: AtomicPtr<u8> = AtomicPtr::new(core::ptr::null_mut());
static HOST_META: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Registers the kernel's neutral `DriverHost` implementation.
pub fn init(host: &'static dyn DriverHost) {
    let raw: *const dyn DriverHost = host;
    // SAFETY: Transmuting a `&'static dyn DriverHost` fat pointer to two machine words on 64-bit.
    let (data, vtable): (*const u8, usize) = unsafe { core::mem::transmute(raw) };
    HOST_META.store(vtable, Ordering::Release);
    HOST_PTR.store(data as *mut u8, Ordering::Release);
}

pub(crate) fn host() -> Option<&'static dyn DriverHost> {
    let data = HOST_PTR.load(Ordering::Acquire);
    if data.is_null() {
        return None;
    }
    let vtable = HOST_META.load(Ordering::Acquire);
    // SAFETY: Both words were stored atomically from a `&'static dyn DriverHost` in `init()`.
    let raw: *const dyn DriverHost = unsafe { core::mem::transmute((data, vtable)) };
    // SAFETY: `raw` points to a `'static` host object.
    Some(unsafe { &*raw })
}

#[cfg(lkpi_builtin_c_drivers)]
unsafe extern "C" {
    fn lkpi_selftest_init() -> i32;
}

/// Runs built-in C drivers linked into `roket-linuxkpi`.
pub fn run_builtin_drivers() -> i32 {
    #[cfg(lkpi_builtin_c_drivers)]
    {
        // SAFETY: `lkpi_selftest_init` is linked statically from `drivers/lkpi_selftest_drv.c`.
        unsafe { lkpi_selftest_init() }
    }
    #[cfg(not(lkpi_builtin_c_drivers))]
    {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;
    use core::sync::atomic::AtomicUsize;

    struct MockHost {
        allocs: AtomicUsize,
        frees: AtomicUsize,
    }

    impl DriverHost for MockHost {
        fn alloc_bytes(&self, size: usize, align: usize) -> *mut u8 {
            self.allocs.fetch_add(1, Ordering::Relaxed);
            let layout = alloc::alloc::Layout::from_size_align(size, align.max(16)).unwrap();
            unsafe { alloc::alloc::alloc(layout) }
        }
        fn dealloc_bytes(&self, p: *mut u8, size: usize, align: usize) {
            self.frees.fetch_add(1, Ordering::Relaxed);
            let layout = alloc::alloc::Layout::from_size_align(size, align.max(16)).unwrap();
            unsafe { alloc::alloc::dealloc(p, layout) };
        }
        fn alloc_dma_pages(&self, _page_count: usize) -> Option<(usize, u64)> {
            None
        }
        fn free_dma_pages(&self, _phys: u64, _page_count: usize) {}
        fn map_mmio(&self, _phys: u64, _len: usize) -> Option<usize> {
            None
        }
        fn unmap_mmio(&self, _virt: usize, _len: usize) {}
        fn pci_enumerate(&self) -> Vec<PciDeviceDesc> {
            alloc::vec![PciDeviceDesc {
                bus: 0,
                device: 0,
                function: 0,
                vendor_id: 0x8086,
                device_id: 0x29C0,
                class_code: 0x06,
                subclass: 0x00,
                prog_if: 0x00,
                irq_line: 0,
            }]
        }
        fn pci_read_cfg_u8(&self, _b: u8, _d: u8, _f: u8, _o: u8) -> u8 { 0 }
        fn pci_read_cfg_u16(&self, _b: u8, _d: u8, _f: u8, o: u8) -> u16 {
            if o == 0 { 0x8086 } else { 0x29C0 }
        }
        fn pci_read_cfg_u32(&self, _b: u8, _d: u8, _f: u8, _o: u8) -> u32 { 0 }
        fn pci_write_cfg_u8(&self, _b: u8, _d: u8, _f: u8, _o: u8, _v: u8) {}
        fn pci_write_cfg_u16(&self, _b: u8, _d: u8, _f: u8, _o: u8, _v: u16) {}
        fn pci_write_cfg_u32(&self, _b: u8, _d: u8, _f: u8, _o: u8, _v: u32) {}
        fn pci_enable_bus_master(&self, _b: u8, _d: u8, _f: u8) {}
        fn pci_read_bar(&self, _b: u8, _d: u8, _f: u8, _i: u8) -> Option<(u64, u64)> { None }
        fn irq_save_disable(&self) -> u64 { 0x200 }
        fn irq_restore(&self, _f: u64) {}
        fn monotonic_ms(&self) -> u64 { 1230 }
        fn busy_wait_us(&self, _us: u64) {}
        fn register_irq(
            &self,
            _irq: u32,
            _h: extern "C" fn(i32, *mut c_void) -> i32,
            _d: *mut c_void,
        ) -> i32 {
            0
        }
        fn unregister_irq(&self, _irq: u32, _d: *mut c_void) {}
        fn load_firmware(&self, _name: &str) -> Option<Vec<u8>> { None }
        fn log_str(&self, _s: &str) {}
    }

    static MOCK: MockHost = MockHost {
        allocs: AtomicUsize::new(0),
        frees: AtomicUsize::new(0),
    };

    #[test]
    fn kmalloc_kzalloc_kfree_roundtrip() {
        init(&MOCK);
        let p = memory::kzalloc(64, 0) as *mut u8;
        assert!(!p.is_null());
        unsafe {
            assert_eq!(ptr::read(p), 0);
            ptr::write(p.add(63), 0xAB);
            assert_eq!(ptr::read(p.add(63)), 0xAB);
        }
        memory::kfree(p as *const c_void);
        assert!(MOCK.allocs.load(Ordering::Relaxed) >= 1);
        assert!(MOCK.frees.load(Ordering::Relaxed) >= 1);
    }

    #[test]
    fn pci_id_matching_class_and_vendor() {
        let dev = PciDeviceDesc {
            bus: 0,
            device: 0,
            function: 0,
            vendor_id: 0x8086,
            device_id: 0x29C0,
            class_code: 0x06,
            subclass: 0x00,
            prog_if: 0x00,
            irq_line: 0,
        };
        let id = pci::PciDeviceId {
            vendor: pci::PCI_ANY_ID,
            device: pci::PCI_ANY_ID,
            subvendor: pci::PCI_ANY_ID,
            subdevice: pci::PCI_ANY_ID,
            class: 0x060000,
            class_mask: 0xFFFF00,
            driver_data: 0,
        };
        assert!(pci::id_matches(&id, &dev));
    }

    #[test]
    fn workqueue_runs_callback() {
        static RAN: AtomicUsize = AtomicUsize::new(0);
        extern "C" fn cb(_w: *mut workqueue::WorkStruct) {
            RAN.fetch_add(1, Ordering::Relaxed);
        }
        let mut work = workqueue::WorkStruct {
            func: Some(cb),
            pending: core::sync::atomic::AtomicU32::new(0),
        };
        assert!(workqueue::roket_lkpi_schedule_work(&mut work));
        assert!(workqueue::roket_lkpi_flush_work(&mut work));
        assert_eq!(RAN.load(Ordering::Relaxed), 1);
    }
}
