use core::arch::asm;
use core::ptr;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::arch::x86_64::port::{inb, outb};
use crate::mm::paging::{self, PageFlags};
use crate::mm::{MmError, PhysAddr, VirtAddr};

pub const TIMER_VECTOR: u8 = 32;
pub const SPURIOUS_VECTOR: u8 = 0xFF;

/// Dedicated higher-half virtual address for the Local APIC MMIO page.
const LAPIC_VIRT_BASE: u64 = 0xFFFF_A000_0000_0000;

const IA32_APIC_BASE_MSR: u32 = 0x1B;
const APIC_BASE_ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;
const APIC_BASE_ENABLE_BIT: u64 = 1 << 11;
const APIC_BASE_X2APIC_BIT: u64 = 1 << 10;

// Local APIC MMIO register offsets (all 32-bit, 16-byte aligned).
const REG_ID: usize = 0x020;
const REG_TPR: usize = 0x080;
const REG_EOI: usize = 0x0B0;
const REG_SVR: usize = 0x0F0;
const REG_ICR_LOW: usize = 0x300;
const REG_ICR_HIGH: usize = 0x310;
const REG_LVT_TIMER: usize = 0x320;
const REG_TIMER_INIT_CNT: usize = 0x380;
const REG_TIMER_CURR_CNT: usize = 0x390;
const REG_TIMER_DIV: usize = 0x3E0;

const SVR_APIC_ENABLE: u32 = 1 << 8;
const LVT_MASKED: u32 = 1 << 16;
const LVT_TIMER_PERIODIC: u32 = 1 << 17;
const TIMER_DIV_16: u32 = 0x3;

// Legacy 8259 PIC ports.
const PIC1_CMD: u16 = 0x20;
const PIC1_DATA: u16 = 0x21;
const PIC2_CMD: u16 = 0xA0;
const PIC2_DATA: u16 = 0xA1;

// PIT channel 2 ports for 10 ms calibration.
const PIT_CH2_DATA: u16 = 0x42;
const PIT_CMD: u16 = 0x43;
const PIT_GATE_PORT: u16 = 0x61;
const PIT_10MS_COUNT: u16 = 11_932; // 1_193_182 Hz / 100 Hz

static LAPIC_BASE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy)]
pub struct ApicInfo {
    pub phys_base: PhysAddr,
    pub lapic_id: u32,
    pub ticks_per_10ms: u32,
}

#[inline]
fn io_wait() {
    // SAFETY: Writing to unused diagnostic port 0x80 in CPL0 creates a ~1 us I/O delay.
    unsafe {
        outb(0x80, 0);
    }
}

/// Remaps the legacy 8259A PICs away from CPU exception vectors (0..31) and
/// masks all legacy IRQ lines so only APIC interrupts are delivered.
pub fn disable_legacy_pic() {
    // SAFETY: Standard 8259A ICW1-ICW4 remap and mask sequence in CPL0.
    unsafe {
        // ICW1: start initialization in cascade mode, ICW4 expected
        outb(PIC1_CMD, 0x11);
        io_wait();
        outb(PIC2_CMD, 0x11);
        io_wait();

        // ICW2: vector offsets (0x20 and 0x28)
        outb(PIC1_DATA, 0x20);
        io_wait();
        outb(PIC2_DATA, 0x28);
        io_wait();

        // ICW3: cascade wiring
        outb(PIC1_DATA, 0x04);
        io_wait();
        outb(PIC2_DATA, 0x02);
        io_wait();

        // ICW4: 8086/88 mode
        outb(PIC1_DATA, 0x01);
        io_wait();
        outb(PIC2_DATA, 0x01);
        io_wait();

        // Mask all IRQs on both master and slave PICs
        outb(PIC1_DATA, 0xFF);
        io_wait();
        outb(PIC2_DATA, 0xFF);
        io_wait();
    }
}

#[inline]
fn rdmsr(msr: u32) -> u64 {
    let low: u32;
    let high: u32;
    // SAFETY: Caller invokes `rdmsr` in CPL0 for a valid architectural MSR.
    unsafe {
        asm!(
            "rdmsr",
            in("ecx") msr,
            out("eax") low,
            out("edx") high,
            options(nomem, nostack, preserves_flags),
        );
    }
    (u64::from(high) << 32) | u64::from(low)
}

#[inline]
fn wrmsr(msr: u32, value: u64) {
    let low = value as u32;
    let high = (value >> 32) as u32;
    // SAFETY: Caller invokes `wrmsr` in CPL0 for a valid architectural MSR.
    unsafe {
        asm!(
            "wrmsr",
            in("ecx") msr,
            in("eax") low,
            in("edx") high,
            options(nomem, nostack, preserves_flags),
        );
    }
}

#[inline]
fn lapic_read(offset: usize) -> u32 {
    let base = LAPIC_BASE.load(Ordering::Acquire);
    if base == 0 {
        return 0;
    }
    let addr = (base as usize + offset) as *const u32;
    // SAFETY: `LAPIC_BASE` points to the mapped, uncacheable 4 KiB LAPIC MMIO
    // page, and `offset` is a valid 16-byte-aligned 32-bit register offset.
    unsafe { ptr::read_volatile(addr) }
}

#[inline]
fn lapic_write(offset: usize, value: u32) {
    let base = LAPIC_BASE.load(Ordering::Acquire);
    if base == 0 {
        return;
    }
    let addr = (base as usize + offset) as *mut u32;
    // SAFETY: `LAPIC_BASE` points to the mapped, uncacheable 4 KiB LAPIC MMIO
    // page, and `offset` is a valid 16-byte-aligned 32-bit register offset.
    unsafe { ptr::write_volatile(addr, value) }
}

/// Signals End-Of-Interrupt to the Local APIC. Lock-free and ISR-safe.
#[inline]
pub fn eoi() {
    lapic_write(REG_EOI, 0);
}

/// Returns the current core's hardware Local APIC ID.
#[inline]
pub fn current_lapic_id() -> u32 {
    lapic_read(REG_ID) >> 24
}

/// Sends a fixed-delivery Inter-Processor Interrupt (IPI) to `target_lapic_id`.
pub fn send_ipi(target_lapic_id: u32, vector: u8) {
    // Wait for any previous IPI delivery to finish (bit 12 = Delivery Status).
    for _ in 0..100_000u32 {
        if (lapic_read(REG_ICR_LOW) & (1 << 12)) == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    lapic_write(REG_ICR_HIGH, target_lapic_id << 24);
    // Level=Assert (1 << 14), Delivery=Fixed (0), Destination=Physical (0).
    lapic_write(REG_ICR_LOW, (1 << 14) | u32::from(vector));
}

/// Enables the Local APIC and periodic timer on an Application Processor (AP).
pub fn init_ap(ticks_per_10ms: u32) {
    let mut apic_msr = rdmsr(IA32_APIC_BASE_MSR);
    apic_msr = (apic_msr | APIC_BASE_ENABLE_BIT) & !APIC_BASE_X2APIC_BIT;
    wrmsr(IA32_APIC_BASE_MSR, apic_msr);

    lapic_write(REG_TPR, 0);
    lapic_write(REG_SVR, SVR_APIC_ENABLE | u32::from(SPURIOUS_VECTOR));
    lapic_write(REG_TIMER_DIV, TIMER_DIV_16);
    lapic_write(REG_LVT_TIMER, LVT_TIMER_PERIODIC | u32::from(TIMER_VECTOR));
    lapic_write(REG_TIMER_INIT_CNT, ticks_per_10ms);
}

/// Calibrates the LAPIC timer over a ~10 ms interval using PIT channel 2.
fn calibrate_timer_10ms() -> u32 {
    lapic_write(REG_TIMER_DIV, TIMER_DIV_16);
    lapic_write(REG_LVT_TIMER, LVT_MASKED | u32::from(TIMER_VECTOR));

    // SAFETY: Accessing PIT channel 2 ports (0x61, 0x43, 0x42) in CPL0 is valid
    // on x86_64 PC/Q35 platforms for one-shot timer calibration.
    unsafe {
        // Gate2 enabled (bit 0 = 1), speaker disabled (bit 1 = 0).
        let gate = (inb(PIT_GATE_PORT) & 0xFC) | 0x01;
        outb(PIT_GATE_PORT, gate);

        // Channel 2, access lobyte/hibyte, mode 0 (interrupt on terminal count), binary.
        outb(PIT_CMD, 0xB0);
        outb(PIT_CH2_DATA, (PIT_10MS_COUNT & 0xFF) as u8);
        outb(PIT_CH2_DATA, (PIT_10MS_COUNT >> 8) as u8);

        // Reset Gate2 low->high to start counting cleanly.
        let gate_low = inb(PIT_GATE_PORT) & !0x01;
        outb(PIT_GATE_PORT, gate_low);
        outb(PIT_GATE_PORT, gate_low | 0x01);
    }

    // Start LAPIC timer from maximum count.
    lapic_write(REG_TIMER_INIT_CNT, u32::MAX);

    // Poll PIT OUT2 (port 0x61 bit 5) with a bounded iteration cap.
    let mut pit_fired = false;
    for _ in 0..5_000_000u32 {
        // SAFETY: Reading PIT status port 0x61 in CPL0 is side-effect-free.
        let status = unsafe { inb(PIT_GATE_PORT) };
        if (status & 0x20) != 0 {
            pit_fired = true;
            break;
        }
        core::hint::spin_loop();
    }

    let remaining = lapic_read(REG_TIMER_CURR_CNT);
    // Stop timer during reconfiguration.
    lapic_write(REG_TIMER_INIT_CNT, 0);

    if !pit_fired {
        return 1_000_000;
    }

    let elapsed = u32::MAX.saturating_sub(remaining);
    elapsed.clamp(10_000, 100_000_000)
}

/// Disables the legacy 8259 PIC, maps and enables the xAPIC, and starts the
/// periodic LAPIC timer at ~100 Hz (10 ms per tick) on `TIMER_VECTOR` (32).
pub fn init() -> Result<ApicInfo, MmError> {
    disable_legacy_pic();

    let mut apic_msr = rdmsr(IA32_APIC_BASE_MSR);
    let phys_base = PhysAddr(apic_msr & APIC_BASE_ADDR_MASK);
    if phys_base.as_u64() == 0 {
        return Err(MmError::InvalidAddress);
    }

    // Ensure xAPIC mode is enabled (and x2APIC bit cleared if set).
    apic_msr = (apic_msr | APIC_BASE_ENABLE_BIT) & !APIC_BASE_X2APIC_BIT;
    wrmsr(IA32_APIC_BASE_MSR, apic_msr);

    let lapic_virt = VirtAddr(LAPIC_VIRT_BASE);
    let mmio_flags = PageFlags::PRESENT
        | PageFlags::WRITABLE
        | PageFlags::WRITE_THROUGH
        | PageFlags::NO_CACHE
        | PageFlags::NO_EXECUTE;
    paging::map_page(lapic_virt, phys_base, mmio_flags)?;

    LAPIC_BASE.store(LAPIC_VIRT_BASE, Ordering::Release);

    // Enable Local APIC via Spurious Interrupt Vector Register and accept all priorities.
    lapic_write(REG_TPR, 0);
    lapic_write(REG_SVR, SVR_APIC_ENABLE | u32::from(SPURIOUS_VECTOR));

    let lapic_id = lapic_read(REG_ID) >> 24;
    let ticks_per_10ms = calibrate_timer_10ms();

    // Start periodic timer at ~100 Hz on vector 32.
    lapic_write(REG_TIMER_DIV, TIMER_DIV_16);
    lapic_write(REG_LVT_TIMER, LVT_TIMER_PERIODIC | u32::from(TIMER_VECTOR));
    lapic_write(REG_TIMER_INIT_CNT, ticks_per_10ms);

    Ok(ApicInfo {
        phys_base,
        lapic_id,
        ticks_per_10ms,
    })
}
