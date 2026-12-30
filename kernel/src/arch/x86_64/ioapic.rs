use core::ptr;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::arch::x86_64::idt::{KEYBOARD_VECTOR, MOUSE_VECTOR};
use crate::mm::paging::{self, PageFlags};
use crate::mm::{MmError, PhysAddr, VirtAddr};

/// Architectural default physical base of the first x86 I/O APIC.
const IOAPIC_DEFAULT_PHYS_BASE: u64 = 0xFEC0_0000;

/// Dedicated higher-half virtual address for the I/O APIC MMIO page (right after LAPIC).
const IOAPIC_VIRT_BASE: u64 = 0xFFFF_A000_0000_1000;

const IOREGSEL_OFFSET: usize = 0x00;
const IOWIN_OFFSET: usize = 0x10;

const REG_IOAPICID: u32 = 0x00;
const REG_IOAPICVER: u32 = 0x01;
const REG_IOREDTBL_BASE: u32 = 0x10;

const REDIR_ACTIVE_LOW: u32 = 1 << 13;
const REDIR_LEVEL: u32 = 1 << 15;
const REDIR_MASKED: u32 = 1 << 16;
/// Standard ISA IRQ1 (i8042 PS/2 keyboard) GSI pin on PC/Q35 platforms.
pub const ISA_KEYBOARD_GSI: u8 = 1;
/// Standard ISA IRQ12 (i8042 PS/2 auxiliary mouse) GSI pin on PC/Q35 platforms.
pub const ISA_MOUSE_GSI: u8 = 12;

static IOAPIC_BASE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy)]
pub struct IoApicInfo {
    pub phys_base: PhysAddr,
    pub ioapic_id: u8,
    pub version: u8,
    pub max_redir_entry: u8,
    pub keyboard_gsi: u8,
    pub keyboard_vector: u8,
    pub mouse_gsi: u8,
    pub mouse_vector: u8,
}

#[inline]
fn ioapic_read(reg: u32) -> u32 {
    let base = IOAPIC_BASE.load(Ordering::Acquire);
    if base == 0 {
        return 0;
    }
    let sel = (base as usize + IOREGSEL_OFFSET) as *mut u32;
    let win = (base as usize + IOWIN_OFFSET) as *const u32;
    // SAFETY: `IOAPIC_BASE` points to the mapped uncacheable 4 KiB IOAPIC MMIO page;
    // `IOREGSEL` (0x00) and `IOWIN` (0x10) are valid 32-bit aligned MMIO registers.
    unsafe {
        ptr::write_volatile(sel, reg);
        ptr::read_volatile(win)
    }
}

#[inline]
fn ioapic_write(reg: u32, value: u32) {
    let base = IOAPIC_BASE.load(Ordering::Acquire);
    if base == 0 {
        return;
    }
    let sel = (base as usize + IOREGSEL_OFFSET) as *mut u32;
    let win = (base as usize + IOWIN_OFFSET) as *mut u32;
    // SAFETY: `IOAPIC_BASE` points to the mapped uncacheable 4 KiB IOAPIC MMIO page;
    // `IOREGSEL` (0x00) and `IOWIN` (0x10) are valid 32-bit aligned MMIO registers.
    unsafe {
        ptr::write_volatile(sel, reg);
        ptr::write_volatile(win, value);
    }
}

/// Routes a single IOAPIC redirection entry `gsi` to `vector` on physical `dest_lapic_id`
/// (Fixed delivery, physical destination, active-high, edge-triggered) safely by masking first.
pub fn route_irq_edge_high(gsi: u8, vector: u8, dest_lapic_id: u32) {
    let reg_low = REG_IOREDTBL_BASE + u32::from(gsi) * 2;
    let reg_high = reg_low + 1;

    // Mask entry first before updating destination high word.
    ioapic_write(reg_low, REDIR_MASKED | u32::from(vector));
    ioapic_write(reg_high, (dest_lapic_id & 0xFF) << 24);
    // Unmask with fixed delivery (000), physical dest (0), active-high (0), edge (0).
    ioapic_write(reg_low, u32::from(vector));
}

/// Routes a single IOAPIC redirection entry `gsi` as active-low, level-triggered
/// (standard PCI INTx delivery) to `vector` on physical `dest_lapic_id`.
pub fn route_irq_level_low(gsi: u8, vector: u8, dest_lapic_id: u32) {
    let reg_low = REG_IOREDTBL_BASE + u32::from(gsi) * 2;
    let reg_high = reg_low + 1;

    ioapic_write(
        reg_low,
        REDIR_MASKED | REDIR_LEVEL | REDIR_ACTIVE_LOW | u32::from(vector),
    );
    ioapic_write(reg_high, (dest_lapic_id & 0xFF) << 24);
    ioapic_write(reg_low, REDIR_LEVEL | REDIR_ACTIVE_LOW | u32::from(vector));
}

/// Masks a single IOAPIC redirection entry `gsi` to silence a stuck level-triggered line.
pub fn mask_irq(gsi: u8) {
    if IOAPIC_BASE.load(Ordering::Acquire) == 0 {
        return;
    }
    let reg_low = REG_IOREDTBL_BASE + u32::from(gsi) * 2;
    let cur = ioapic_read(reg_low);
    ioapic_write(reg_low, cur | REDIR_MASKED);
}

/// Maps the x86 I/O APIC, masks unused redirection pins, and routes ISA IRQ 1
/// (PS/2 keyboard) to `KEYBOARD_VECTOR` (33) targeting `dest_lapic_id`.
pub fn init(dest_lapic_id: u32) -> Result<IoApicInfo, MmError> {
    let phys_base = PhysAddr(IOAPIC_DEFAULT_PHYS_BASE);
    let virt_base = VirtAddr(IOAPIC_VIRT_BASE);
    let mmio_flags = PageFlags::PRESENT
        | PageFlags::WRITABLE
        | PageFlags::WRITE_THROUGH
        | PageFlags::NO_CACHE
        | PageFlags::NO_EXECUTE;

    paging::map_page(virt_base, phys_base, mmio_flags)?;
    IOAPIC_BASE.store(IOAPIC_VIRT_BASE, Ordering::Release);

    let raw_id = ioapic_read(REG_IOAPICID);
    let raw_ver = ioapic_read(REG_IOAPICVER);
    let version = (raw_ver & 0xFF) as u8;
    let max_redir = ((raw_ver >> 16) & 0xFF) as u8;
    if version == 0 || version == 0xFF || max_redir < ISA_KEYBOARD_GSI {
        return Err(MmError::InvalidAddress);
    }

    // Ensure all IOAPIC pins start cleanly masked before enabling GSI 1.
    for pin in 0..=max_redir {
        let reg_low = REG_IOREDTBL_BASE + u32::from(pin) * 2;
        let cur = ioapic_read(reg_low);
        ioapic_write(reg_low, cur | REDIR_MASKED);
    }

    route_irq_edge_high(ISA_KEYBOARD_GSI, KEYBOARD_VECTOR, dest_lapic_id);
    if max_redir >= ISA_MOUSE_GSI {
        route_irq_edge_high(ISA_MOUSE_GSI, MOUSE_VECTOR, dest_lapic_id);
    }

    Ok(IoApicInfo {
        phys_base,
        ioapic_id: ((raw_id >> 24) & 0x0F) as u8,
        version,
        max_redir_entry: max_redir,
        keyboard_gsi: ISA_KEYBOARD_GSI,
        keyboard_vector: KEYBOARD_VECTOR,
        mouse_gsi: ISA_MOUSE_GSI,
        mouse_vector: MOUSE_VECTOR,
    })
}
