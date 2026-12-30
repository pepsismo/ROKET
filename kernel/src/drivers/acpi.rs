use alloc::vec::Vec;
use core::mem::size_of;
use core::ptr;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::error::KernelError;
use crate::mm::paging::{self, PageFlags};
use crate::mm::{PAGE_MASK, PAGE_SIZE, PhysAddr, VirtAddr};
use crate::sync::spinlock::SpinLock;

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct RsdpV1 {
    signature: [u8; 8],
    checksum: u8,
    oem_id: [u8; 6],
    revision: u8,
    rsdt_addr: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct RsdpV2 {
    v1: RsdpV1,
    length: u32,
    xsdt_addr: u64,
    ext_checksum: u8,
    reserved: [u8; 3],
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct SdtHeader {
    signature: [u8; 4],
    length: u32,
    revision: u8,
    checksum: u8,
    oem_id: [u8; 6],
    oem_table_id: [u8; 8],
    oem_revision: u32,
    creator_id: u32,
    creator_revision: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct MadtHeader {
    hdr: SdtHeader,
    lapic_addr: u32,
    flags: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct McfgEntry {
    base_addr: u64,
    segment_group: u16,
    start_bus: u8,
    end_bus: u8,
    _reserved: u32,
}

const _: () = assert!(size_of::<RsdpV1>() == 20);
const _: () = assert!(size_of::<RsdpV2>() == 36);
const _: () = assert!(size_of::<SdtHeader>() == 36);
const _: () = assert!(size_of::<MadtHeader>() == 44);
const _: () = assert!(size_of::<McfgEntry>() == 16);

const ACPI_DEFAULT_LAPIC_PHYS: u64 = 0xFEE0_0000;
const ACPI_VIRT_BASE: u64 = 0xFFFF_A500_0000_0000;
static NEXT_ACPI_VIRT: AtomicU64 = AtomicU64::new(ACPI_VIRT_BASE);

#[derive(Debug, Clone)]
pub struct AcpiInfo {
    pub revision: u8,
    pub lapic_phys: u64,
    pub ioapic_phys: Option<u64>,
    pub cpu_lapic_ids: Vec<u8>,
    pub ecam_base: Option<u64>,
    pub ecam_bus_start: u8,
    pub ecam_bus_end: u8,
}

static ACPI_INFO: SpinLock<Option<AcpiInfo>> = SpinLock::new(None);

fn map_acpi_region(phys: u64, len: usize) -> Result<u64, KernelError> {
    let page_phys = phys & !PAGE_MASK;
    let offset = phys - page_phys;
    let total = offset
        .checked_add(len.max(1) as u64)
        .ok_or(KernelError::BadAddress)?;
    let pages = ((total + PAGE_MASK) & !PAGE_MASK) / PAGE_SIZE as u64;
    let virt_base = NEXT_ACPI_VIRT.fetch_add(pages * PAGE_SIZE as u64, Ordering::Relaxed);
    let flags = PageFlags::PRESENT | PageFlags::NO_EXECUTE;
    for i in 0..pages {
        let va = VirtAddr(virt_base + i * PAGE_SIZE as u64);
        let pa = PhysAddr(page_phys + i * PAGE_SIZE as u64);
        paging::map_page(va, pa, flags).map_err(|_| KernelError::IoError)?;
    }
    Ok(virt_base + offset)
}

fn sum_bytes(virt: u64, len: usize) -> u8 {
    let mut sum = 0u8;
    // SAFETY: Caller guarantees `[virt, virt + len)` is mapped via HHDM.
    unsafe {
        let p = virt as *const u8;
        for i in 0..len {
            sum = sum.wrapping_add(ptr::read_unaligned(p.add(i)));
        }
    }
    sum
}

fn parse_madt(virt: u64, total_len: usize, info: &mut AcpiInfo) {
    if total_len < size_of::<MadtHeader>() {
        return;
    }
    // SAFETY: Bounds checked above; `MadtHeader` is read unaligned.
    let madt = unsafe { ptr::read_unaligned(virt as *const MadtHeader) };
    let lapic_addr = madt.lapic_addr;
    if lapic_addr != 0 {
        info.lapic_phys = u64::from(lapic_addr);
    }

    let mut off = size_of::<MadtHeader>();
    while off + 2 <= total_len {
        // SAFETY: `off + 2 <= total_len` inside mapped MADT table.
        let (entry_type, entry_len) = unsafe {
            let p = (virt as *const u8).add(off);
            (ptr::read_unaligned(p), ptr::read_unaligned(p.add(1)) as usize)
        };
        if entry_len < 2 || off + entry_len > total_len {
            break;
        }
        match entry_type {
            // Type 0: Processor Local APIC
            0 if entry_len >= 8 => {
                // SAFETY: Bounds checked above.
                let (apic_id, flags) = unsafe {
                    let p = (virt as *const u8).add(off);
                    let id = ptr::read_unaligned(p.add(3));
                    let fl = ptr::read_unaligned(p.add(4) as *const u32);
                    (id, fl)
                };
                // Bit 0 = Enabled, Bit 1 = Online Capable
                if (flags & 0x3) != 0 && info.cpu_lapic_ids.len() < 64 {
                    info.cpu_lapic_ids.push(apic_id);
                }
            }
            // Type 1: I/O APIC
            1 if entry_len >= 12 && info.ioapic_phys.is_none() => {
                // SAFETY: Bounds checked above.
                let addr = unsafe {
                    let p = (virt as *const u8).add(off + 4) as *const u32;
                    ptr::read_unaligned(p)
                };
                if addr != 0 {
                    info.ioapic_phys = Some(u64::from(addr));
                }
            }
            // Type 5: Local APIC Address Override (64-bit)
            5 if entry_len >= 12 => {
                // SAFETY: Bounds checked above.
                let addr = unsafe {
                    let p = (virt as *const u8).add(off + 4) as *const u64;
                    ptr::read_unaligned(p)
                };
                if addr != 0 {
                    info.lapic_phys = addr;
                }
            }
            _ => {}
        }
        off += entry_len;
    }
}

fn parse_mcfg(virt: u64, total_len: usize, info: &mut AcpiInfo) {
    let header_len = size_of::<SdtHeader>() + 8; // 36-byte SDT header + 8-byte reserved
    if total_len < header_len + size_of::<McfgEntry>() {
        return;
    }
    // SAFETY: Bounds checked above; `McfgEntry` is read unaligned.
    let entry = unsafe { ptr::read_unaligned((virt as *const u8).add(header_len) as *const McfgEntry) };
    let base = entry.base_addr;
    if base != 0 {
        info.ecam_base = Some(base);
        info.ecam_bus_start = entry.start_bus;
        info.ecam_bus_end = entry.end_bus;
    }
}

/// Parses ACPI RSDP (v1/v2) and discovers MADT (LAPIC/IOAPIC/CPUs) and MCFG (PCIe ECAM).
pub fn init(rsdp_addr: u64, hhdm_offset: u64) -> Result<AcpiInfo, KernelError> {
    if rsdp_addr == 0 {
        return Err(KernelError::NotFound);
    }

    let rsdp_phys = if rsdp_addr >= hhdm_offset {
        rsdp_addr - hhdm_offset
    } else {
        rsdp_addr
    };
    let rsdp_virt = map_acpi_region(rsdp_phys, 256)?;
    // SAFETY: `rsdp_virt` maps 256 bytes starting at `rsdp_phys`.
    let v1 = unsafe { ptr::read_unaligned(rsdp_virt as *const RsdpV1) };
    if &v1.signature != b"RSD PTR " {
        return Err(KernelError::InvalidArgument);
    }
    if sum_bytes(rsdp_virt, size_of::<RsdpV1>()) != 0 {
        return Err(KernelError::InvalidArgument);
    }

    let mut info = AcpiInfo {
        revision: v1.revision,
        lapic_phys: ACPI_DEFAULT_LAPIC_PHYS,
        ioapic_phys: None,
        cpu_lapic_ids: Vec::new(),
        ecam_base: None,
        ecam_bus_start: 0,
        ecam_bus_end: 0,
    };

    let (use_xsdt, sdt_phys) = if v1.revision >= 2 {
        // SAFETY: ACPI v2+ RSDP is 36 bytes.
        let v2 = unsafe { ptr::read_unaligned(rsdp_virt as *const RsdpV2) };
        let ext_len = (v2.length as usize).max(size_of::<RsdpV2>()).min(256);
        let xsdt = v2.xsdt_addr;
        if xsdt != 0 && sum_bytes(rsdp_virt, ext_len) == 0 {
            (true, xsdt)
        } else {
            (false, u64::from(v1.rsdt_addr))
        }
    } else {
        (false, u64::from(v1.rsdt_addr))
    };

    if sdt_phys == 0 {
        return Err(KernelError::NotFound);
    }

    let sdt_hdr_virt = map_acpi_region(sdt_phys, size_of::<SdtHeader>())?;
    // SAFETY: `sdt_hdr_virt` maps `SdtHeader`.
    let sdt_hdr = unsafe { ptr::read_unaligned(sdt_hdr_virt as *const SdtHeader) };
    let sdt_len = sdt_hdr.length as usize;
    if sdt_len < size_of::<SdtHeader>() || sdt_len > 65536 {
        return Err(KernelError::InvalidArgument);
    }
    let sdt_virt = map_acpi_region(sdt_phys, sdt_len)?;
    if sum_bytes(sdt_virt, sdt_len) != 0 {
        return Err(KernelError::InvalidArgument);
    }

    let entry_size = if use_xsdt { 8usize } else { 4usize };
    let entries_len = sdt_len - size_of::<SdtHeader>();
    let entry_count = (entries_len / entry_size).min(128);

    for i in 0..entry_count {
        let entry_off = size_of::<SdtHeader>() + i * entry_size;
        // SAFETY: Bounds checked against `sdt_len`.
        let table_phys = unsafe {
            let p = (sdt_virt as *const u8).add(entry_off);
            if use_xsdt {
                ptr::read_unaligned(p as *const u64)
            } else {
                u64::from(ptr::read_unaligned(p as *const u32))
            }
        };
        if table_phys == 0 {
            continue;
        }
        let Ok(hdr_virt) = map_acpi_region(table_phys, size_of::<SdtHeader>()) else {
            continue;
        };
        // SAFETY: `hdr_virt` maps `SdtHeader`.
        let hdr = unsafe { ptr::read_unaligned(hdr_virt as *const SdtHeader) };
        let tlen = hdr.length as usize;
        if tlen < size_of::<SdtHeader>() || tlen > 1024 * 1024 {
            continue;
        }
        let Ok(table_virt) = map_acpi_region(table_phys, tlen) else {
            continue;
        };
        if sum_bytes(table_virt, tlen) != 0 {
            continue;
        }
        match &hdr.signature {
            b"APIC" => parse_madt(table_virt, tlen, &mut info),
            b"MCFG" => parse_mcfg(table_virt, tlen, &mut info),
            _ => {}
        }
    }

    *ACPI_INFO.lock_irqsave() = Some(info.clone());
    Ok(info)
}

#[allow(dead_code)]
pub fn info() -> Option<AcpiInfo> {
    ACPI_INFO.lock_irqsave().clone()
}
