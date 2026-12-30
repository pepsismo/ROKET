use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::mem::{offset_of, size_of};
use core::ptr;

use crate::PciDeviceDesc;

pub const PCI_ANY_ID: u32 = 0xFFFF_FFFF;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PciDeviceId {
    pub vendor: u32,
    pub device: u32,
    pub subvendor: u32,
    pub subdevice: u32,
    pub class: u32,
    pub class_mask: u32,
    pub driver_data: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PciDev {
    pub vendor: u16,
    pub device: u16,
    pub bus_num: u8,
    pub slot_num: u8,
    pub func_num: u8,
    pub irq: u8,
    pub class_code: u32,
    pub driver_data: *mut c_void,
    pub bar_start: [u64; 6],
    pub bar_len: [u64; 6],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PciDriver {
    pub name: *const u8,
    pub id_table: *const PciDeviceId,
    pub probe: Option<extern "C" fn(*mut PciDev, *const PciDeviceId) -> i32>,
    pub remove: Option<extern "C" fn(*mut PciDev)>,
}

const _: () = assert!(size_of::<PciDeviceId>() == 32);
const _: () = assert!(offset_of!(PciDeviceId, class) == 16);
const _: () = assert!(offset_of!(PciDeviceId, driver_data) == 24);
const _: () = assert!(offset_of!(PciDev, driver_data) == 16);
const _: () = assert!(offset_of!(PciDev, bar_start) == 24);
const _: () = assert!(offset_of!(PciDriver, probe) == 16);

pub fn id_matches(id: &PciDeviceId, dev: &PciDeviceDesc) -> bool {
    if id.vendor == 0 && id.device == 0 && id.class == 0 && id.class_mask == 0 {
        return false;
    }
    if id.vendor != PCI_ANY_ID && id.vendor != u32::from(dev.vendor_id) {
        return false;
    }
    if id.device != PCI_ANY_ID && id.device != u32::from(dev.device_id) {
        return false;
    }
    if id.class_mask != 0 {
        let dev_class = (u32::from(dev.class_code) << 16)
            | (u32::from(dev.subclass) << 8)
            | u32::from(dev.prog_if);
        if (dev_class & id.class_mask) != (id.class & id.class_mask) {
            return false;
        }
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn pci_register_driver(drv: *mut PciDriver) -> i32 {
    if drv.is_null() {
        return -22; // -EINVAL
    }
    let Some(h) = crate::host() else {
        return -19; // -ENODEV
    };
    // SAFETY: Caller passes a valid `PciDriver` with NUL-terminated `id_table`.
    let (id_table, probe) = unsafe { ((*drv).id_table, (*drv).probe) };
    let Some(probe_fn) = probe else {
        return 0;
    };
    if id_table.is_null() {
        return 0;
    }

    let mut ids = Vec::new();
    for i in 0..64usize {
        // SAFETY: Scanning bounded `id_table` until all-zero sentinel entry.
        let id = unsafe { ptr::read(id_table.add(i)) };
        if id.vendor == 0 && id.device == 0 && id.class == 0 && id.class_mask == 0 {
            break;
        }
        ids.push(id);
    }

    let devs = h.pci_enumerate();
    for dev in devs {
        let Some(matched) = ids.iter().find(|id| id_matches(id, &dev)) else {
            continue;
        };
        let mut bar_start = [0u64; 6];
        let mut bar_len = [0u64; 6];
        // Avoid probing BARs on Host Bridge (0x06/0x00) which has no standard MMIO BARs.
        if !(dev.class_code == 0x06 && dev.subclass == 0x00) {
            for b in 0u8..6 {
                if let Some((start, len)) = h.pci_read_bar(dev.bus, dev.device, dev.function, b) {
                    bar_start[b as usize] = start;
                    bar_len[b as usize] = len;
                }
            }
        }
        let class_code = (u32::from(dev.class_code) << 16)
            | (u32::from(dev.subclass) << 8)
            | u32::from(dev.prog_if);
        let pdev = Box::into_raw(Box::new(PciDev {
            vendor: dev.vendor_id,
            device: dev.device_id,
            bus_num: dev.bus,
            slot_num: dev.device,
            func_num: dev.function,
            irq: dev.irq_line,
            class_code,
            driver_data: ptr::null_mut(),
            bar_start,
            bar_len,
        }));
        let rc = probe_fn(pdev, matched);
        if rc != 0 {
            // SAFETY: `pdev` was allocated via `Box::into_raw` above and probe failed.
            unsafe {
                drop(Box::from_raw(pdev));
            }
            return rc;
        }
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn pci_unregister_driver(_drv: *mut PciDriver) {}

#[unsafe(no_mangle)]
pub extern "C" fn pci_enable_device(_dev: *mut PciDev) -> i32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn pci_disable_device(_dev: *mut PciDev) {}

#[unsafe(no_mangle)]
pub extern "C" fn pci_set_master(dev: *mut PciDev) {
    if dev.is_null() {
        return;
    }
    if let Some(h) = crate::host() {
        // SAFETY: Caller passed a valid `PciDev`.
        unsafe {
            h.pci_enable_bus_master((*dev).bus_num, (*dev).slot_num, (*dev).func_num);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn pci_resource_start(dev: *mut PciDev, bar: i32) -> u64 {
    if dev.is_null() || !(0..6).contains(&bar) {
        return 0;
    }
    // SAFETY: Caller passed a valid `PciDev` and `bar` in `0..6`.
    unsafe { (*dev).bar_start[bar as usize] }
}

#[unsafe(no_mangle)]
pub extern "C" fn pci_resource_len(dev: *mut PciDev, bar: i32) -> u64 {
    if dev.is_null() || !(0..6).contains(&bar) {
        return 0;
    }
    // SAFETY: Caller passed a valid `PciDev` and `bar` in `0..6`.
    unsafe { (*dev).bar_len[bar as usize] }
}

#[unsafe(no_mangle)]
pub extern "C" fn pci_iomap(dev: *mut PciDev, bar: i32, max_len: usize) -> *mut c_void {
    let start = pci_resource_start(dev, bar);
    let len = pci_resource_len(dev, bar) as usize;
    let map_len = if max_len > 0 && max_len < len {
        max_len
    } else {
        len
    };
    if start == 0 || map_len == 0 {
        return ptr::null_mut();
    }
    crate::memory::ioremap(start, map_len)
}

#[unsafe(no_mangle)]
pub extern "C" fn pci_iounmap(_dev: *mut PciDev, addr: *mut c_void) {
    crate::memory::iounmap(addr);
}

#[unsafe(no_mangle)]
pub extern "C" fn pci_read_config_byte(dev: *mut PciDev, offset: i32, val: *mut u8) -> i32 {
    if dev.is_null() || val.is_null() || !(0..256).contains(&offset) {
        return -22;
    }
    let Some(h) = crate::host() else {
        return -19;
    };
    // SAFETY: Validated non-null pointers.
    unsafe {
        let v = h.pci_read_cfg_u8((*dev).bus_num, (*dev).slot_num, (*dev).func_num, offset as u8);
        ptr::write(val, v);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn pci_read_config_word(dev: *mut PciDev, offset: i32, val: *mut u16) -> i32 {
    if dev.is_null() || val.is_null() || !(0..256).contains(&offset) {
        return -22;
    }
    let Some(h) = crate::host() else {
        return -19;
    };
    // SAFETY: Validated non-null pointers.
    unsafe {
        let v = h.pci_read_cfg_u16((*dev).bus_num, (*dev).slot_num, (*dev).func_num, offset as u8);
        ptr::write(val, v);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn pci_read_config_dword(dev: *mut PciDev, offset: i32, val: *mut u32) -> i32 {
    if dev.is_null() || val.is_null() || !(0..256).contains(&offset) {
        return -22;
    }
    let Some(h) = crate::host() else {
        return -19;
    };
    // SAFETY: Validated non-null pointers.
    unsafe {
        let v = h.pci_read_cfg_u32((*dev).bus_num, (*dev).slot_num, (*dev).func_num, offset as u8);
        ptr::write(val, v);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn pci_write_config_byte(dev: *mut PciDev, offset: i32, val: u8) -> i32 {
    if dev.is_null() || !(0..256).contains(&offset) {
        return -22;
    }
    let Some(h) = crate::host() else {
        return -19;
    };
    // SAFETY: Validated non-null `dev`.
    unsafe {
        h.pci_write_cfg_u8((*dev).bus_num, (*dev).slot_num, (*dev).func_num, offset as u8, val);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn pci_write_config_word(dev: *mut PciDev, offset: i32, val: u16) -> i32 {
    if dev.is_null() || !(0..256).contains(&offset) {
        return -22;
    }
    let Some(h) = crate::host() else {
        return -19;
    };
    // SAFETY: Validated non-null `dev`.
    unsafe {
        h.pci_write_cfg_u16((*dev).bus_num, (*dev).slot_num, (*dev).func_num, offset as u8, val);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn pci_write_config_dword(dev: *mut PciDev, offset: i32, val: u32) -> i32 {
    if dev.is_null() || !(0..256).contains(&offset) {
        return -22;
    }
    let Some(h) = crate::host() else {
        return -19;
    };
    // SAFETY: Validated non-null `dev`.
    unsafe {
        h.pci_write_cfg_u32((*dev).bus_num, (*dev).slot_num, (*dev).func_num, offset as u8, val);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn pci_set_drvdata(dev: *mut PciDev, data: *mut c_void) {
    if dev.is_null() {
        return;
    }
    // SAFETY: Caller passed a valid `PciDev`.
    unsafe {
        (*dev).driver_data = data;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn pci_get_drvdata(dev: *mut PciDev) -> *mut c_void {
    if dev.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: Caller passed a valid `PciDev`.
    unsafe { (*dev).driver_data }
}
