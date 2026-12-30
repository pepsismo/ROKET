use crate::arch::x86_64::port::{inl, outl};

const PCI_CONFIG_ADDR: u16 = 0xCF8;
const PCI_CONFIG_DATA: u16 = 0xCFC;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PciAddress {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct PciDevice {
    pub addr: PciAddress,
    pub vendor_id: u16,
    pub device_id: u16,
    #[allow(dead_code)]
    pub class_code: u8,
    #[allow(dead_code)]
    pub subclass: u8,
}

#[inline]
fn config_address(addr: PciAddress, offset: u8) -> u32 {
    0x8000_0000
        | (u32::from(addr.bus) << 16)
        | (u32::from(addr.device & 0x1F) << 11)
        | (u32::from(addr.function & 0x07) << 8)
        | u32::from(offset & 0xFC)
}

pub fn read_u32(addr: PciAddress, offset: u8) -> u32 {
    // SAFETY: Accessing standard x86_64 PCI Configuration Mechanism 1 ports
    // (0xCF8/0xCFC) in CPL0 is valid on PC/Q35 platforms.
    unsafe {
        outl(PCI_CONFIG_ADDR, config_address(addr, offset));
        inl(PCI_CONFIG_DATA)
    }
}

pub fn write_u32(addr: PciAddress, offset: u8, value: u32) {
    // SAFETY: Writing PCI configuration space via ports 0xCF8/0xCFC in CPL0.
    unsafe {
        outl(PCI_CONFIG_ADDR, config_address(addr, offset));
        outl(PCI_CONFIG_DATA, value);
    }
}

pub fn read_u16(addr: PciAddress, offset: u8) -> u16 {
    let shift = (offset & 2) * 8;
    ((read_u32(addr, offset) >> shift) & 0xFFFF) as u16
}

pub fn read_u8(addr: PciAddress, offset: u8) -> u8 {
    let shift = (offset & 3) * 8;
    ((read_u32(addr, offset) >> shift) & 0xFF) as u8
}

pub fn write_u16(addr: PciAddress, offset: u8, value: u16) {
    let shift = (offset & 2) * 8;
    let mask = !(0xFFFFu32 << shift);
    let cur = read_u32(addr, offset);
    write_u32(addr, offset, (cur & mask) | (u32::from(value) << shift));
}

pub fn write_u8(addr: PciAddress, offset: u8, value: u8) {
    let shift = (offset & 3) * 8;
    let mask = !(0xFFu32 << shift);
    let cur = read_u32(addr, offset);
    write_u32(addr, offset, (cur & mask) | (u32::from(value) << shift));
}

/// Returns `(phys_base, size_bytes)` for an MMIO BAR (`0..6`), restoring the BAR register.
/// Returns `None` for I/O or unimplemented BARs.
pub fn read_bar_info(addr: PciAddress, bar_index: u8) -> Option<(u64, u64)> {
    if bar_index >= 6 {
        return None;
    }
    let reg = 0x10 + bar_index * 4;
    let rflags: u64;
    // SAFETY: Reading/saving RFLAGS and masking interrupts briefly while probing PCI BAR sizing.
    unsafe {
        core::arch::asm!("pushfq; pop {}; cli", out(reg) rflags, options(nomem, preserves_flags));
    }

    let orig_low = read_u32(addr, reg);
    let result = if (orig_low & 0x1) != 0 {
        None
    } else {
        let bar_type = (orig_low >> 1) & 0x3;
        if bar_type == 0x2 && bar_index + 1 < 6 {
            let orig_high = read_u32(addr, reg + 4);
            let phys = (u64::from(orig_high) << 32) | u64::from(orig_low & !0xF);
            write_u32(addr, reg, 0xFFFF_FFFF);
            write_u32(addr, reg + 4, 0xFFFF_FFFF);
            let mask_low = read_u32(addr, reg) & !0xF;
            let mask_high = read_u32(addr, reg + 4);
            write_u32(addr, reg, orig_low);
            write_u32(addr, reg + 4, orig_high);
            let mask = (u64::from(mask_high) << 32) | u64::from(mask_low);
            let size = if mask == 0 { 0 } else { (!mask).wrapping_add(1) };
            if phys == 0 || size == 0 {
                None
            } else {
                Some((phys, size))
            }
        } else {
            let phys = u64::from(orig_low & !0xF);
            write_u32(addr, reg, 0xFFFF_FFFF);
            let mask = u64::from(read_u32(addr, reg) & !0xF);
            write_u32(addr, reg, orig_low);
            let size = if mask == 0 {
                0
            } else {
                ((!mask) & 0xFFFF_FFFF).wrapping_add(1)
            };
            if phys == 0 || size == 0 {
                None
            } else {
                Some((phys, size))
            }
        }
    };

    if (rflags & 0x200) != 0 {
        // SAFETY: Restoring IF flag saved at entry.
        unsafe {
            core::arch::asm!("sti", options(nomem, nostack));
        }
    }
    result
}

/// Enumerates all present PCI functions on bus 0.
pub fn enumerate_all() -> alloc::vec::Vec<PciDevice> {
    let mut out = alloc::vec::Vec::new();
    for device in 0u8..32 {
        let base_addr = PciAddress {
            bus: 0,
            device,
            function: 0,
        };
        let v0 = read_u16(base_addr, 0x00);
        if v0 == 0xFFFF {
            continue;
        }
        let header_type = read_u8(base_addr, 0x0E);
        let max_func = if (header_type & 0x80) != 0 { 8 } else { 1 };
        for function in 0u8..max_func {
            let addr = PciAddress {
                bus: 0,
                device,
                function,
            };
            let vid = read_u16(addr, 0x00);
            if vid == 0xFFFF {
                continue;
            }
            let did = read_u16(addr, 0x02);
            let cc = read_u8(addr, 0x0B);
            let sc = read_u8(addr, 0x0A);
            out.push(PciDevice {
                addr,
                vendor_id: vid,
                device_id: did,
                class_code: cc,
                subclass: sc,
            });
        }
    }
    out
}

/// Enables I/O space, Memory space, and Bus Mastering on a PCI function.
pub fn enable_bus_master(addr: PciAddress) {
    let mut cmd_status = read_u32(addr, 0x04);
    cmd_status |= 0x0007; // IO Space (bit 0) | Mem Space (bit 1) | Bus Master (bit 2)
    write_u32(addr, 0x04, cmd_status);
}

/// Reads the 64-bit or 32-bit MMIO physical base address from BAR `bar_index` (`0..6`).
pub fn read_mmio_bar(addr: PciAddress, bar_index: u8) -> Option<u64> {
    if bar_index >= 6 {
        return None;
    }
    let reg = 0x10 + bar_index * 4;
    let bar_low = read_u32(addr, reg);
    // Bit 0 == 1 means I/O BAR, not MMIO.
    if (bar_low & 0x1) != 0 {
        return None;
    }
    let bar_type = (bar_low >> 1) & 0x3;
    let base_low = u64::from(bar_low & !0xF);
    if bar_type == 0x2 {
        if bar_index + 1 >= 6 {
            return None;
        }
        let bar_high = read_u32(addr, reg + 4);
        Some((u64::from(bar_high) << 32) | base_low)
    } else {
        Some(base_low)
    }
}

/// Finds all PCI devices matching `vendor_id` and any `device_id` in `device_ids` on bus 0.
pub fn find_all_devices(vendor_id: u16, device_ids: &[u16]) -> alloc::vec::Vec<PciDevice> {
    let mut out = alloc::vec::Vec::new();
    for device in 0u8..32 {
        let base_addr = PciAddress {
            bus: 0,
            device,
            function: 0,
        };
        let v0 = read_u16(base_addr, 0x00);
        if v0 == 0xFFFF {
            continue;
        }
        let header_type = read_u8(base_addr, 0x0E);
        let max_func = if (header_type & 0x80) != 0 { 8 } else { 1 };
        for function in 0u8..max_func {
            let addr = PciAddress {
                bus: 0,
                device,
                function,
            };
            let vid = read_u16(addr, 0x00);
            if vid != vendor_id {
                continue;
            }
            let did = read_u16(addr, 0x02);
            if device_ids.contains(&did) {
                let class_code = read_u8(addr, 0x0B);
                let subclass = read_u8(addr, 0x0A);
                out.push(PciDevice {
                    addr,
                    vendor_id: vid,
                    device_id: did,
                    class_code,
                    subclass,
                });
            }
        }
    }
    out
}

/// Finds the first PCI device matching `vendor_id` and any `device_id` in `device_ids`
/// on bus 0.
pub fn find_device(vendor_id: u16, device_ids: &[u16]) -> Option<PciDevice> {
    for device in 0u8..32 {
        let base_addr = PciAddress {
            bus: 0,
            device,
            function: 0,
        };
        let v0 = read_u16(base_addr, 0x00);
        if v0 == 0xFFFF {
            continue;
        }
        let header_type = read_u8(base_addr, 0x0E);
        let max_func = if (header_type & 0x80) != 0 { 8 } else { 1 };

        for function in 0u8..max_func {
            let addr = PciAddress {
                bus: 0,
                device,
                function,
            };
            let vid = read_u16(addr, 0x00);
            if vid != vendor_id {
                continue;
            }
            let did = read_u16(addr, 0x02);
            if device_ids.contains(&did) {
                let class_code = read_u8(addr, 0x0B);
                let subclass = read_u8(addr, 0x0A);
                return Some(PciDevice {
                    addr,
                    vendor_id: vid,
                    device_id: did,
                    class_code,
                    subclass,
                });
            }
        }
    }
    None
}

/// Finds all PCI devices matching `class_code`, `subclass`, and optional `prog_if` on bus 0.
pub fn find_all_by_class(
    class_code: u8,
    subclass: u8,
    prog_if: Option<u8>,
) -> alloc::vec::Vec<PciDevice> {
    let mut out = alloc::vec::Vec::new();
    for device in 0u8..32 {
        let base_addr = PciAddress {
            bus: 0,
            device,
            function: 0,
        };
        let v0 = read_u16(base_addr, 0x00);
        if v0 == 0xFFFF {
            continue;
        }
        let header_type = read_u8(base_addr, 0x0E);
        let max_func = if (header_type & 0x80) != 0 { 8 } else { 1 };
        for function in 0u8..max_func {
            let addr = PciAddress {
                bus: 0,
                device,
                function,
            };
            let vid = read_u16(addr, 0x00);
            if vid == 0xFFFF {
                continue;
            }
            let cc = read_u8(addr, 0x0B);
            let sc = read_u8(addr, 0x0A);
            let pi = read_u8(addr, 0x09);
            if cc == class_code && sc == subclass && prog_if.is_none_or(|want| pi == want) {
                let did = read_u16(addr, 0x02);
                out.push(PciDevice {
                    addr,
                    vendor_id: vid,
                    device_id: did,
                    class_code: cc,
                    subclass: sc,
                });
            }
        }
    }
    out
}
