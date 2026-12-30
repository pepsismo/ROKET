pub mod apic;
pub mod context;
pub mod gdt;
pub mod idt;
pub mod ioapic;
pub mod port;
pub mod smp;
pub mod syscall;

use core::arch::asm;

/// Enables maskable hardware interrupts (`sti`).
#[inline]
pub fn enable_interrupts() {
    // SAFETY: Caller ensures IDT and interrupt controller (APIC) are initialized
    // before enabling maskable interrupts in CPL0.
    unsafe {
        asm!("sti", options(nomem, nostack, preserves_flags));
    }
}

/// Disables maskable hardware interrupts (`cli`).
#[inline]
pub fn disable_interrupts() {
    // SAFETY: Executing `cli` in CPL0 safely masks hardware interrupts.
    unsafe {
        asm!("cli", options(nomem, nostack, preserves_flags));
    }
}

/// Halts the CPU until the next interrupt arrives (`hlt`).
#[inline]
pub fn halt_once() {
    // SAFETY: Executing `hlt` in CPL0 pauses the core until an interrupt fires.
    unsafe {
        asm!("hlt", options(nomem, nostack, preserves_flags));
    }
}

/// Enables x86_64 SSE/SSE2 instructions (required by System V AMD64 and Win64
/// user-space ABIs) by clearing `CR0.EM`, setting `CR0.MP`, and enabling
/// `CR4.OSFXSR` and `CR4.OSXMMEXCPT`.
pub fn enable_sse() {
    // SAFETY: Configuring CR0/CR4 SSE control bits in CPL0 is standard on all
    // x86_64 CPUs (SSE2 is architectural in x86_64).
    unsafe {
        let mut cr0: u64;
        asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack, preserves_flags));
        cr0 &= !(1 << 2); // Clear CR0.EM (emulation)
        cr0 |= 1 << 1; // Set CR0.MP (monitor coprocessor)
        asm!("mov cr0, {}", in(reg) cr0, options(nomem, nostack, preserves_flags));

        let mut cr4: u64;
        asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack, preserves_flags));
        cr4 |= (1 << 9) | (1 << 10); // Set CR4.OSFXSR and CR4.OSXMMEXCPT
        asm!("mov cr4, {}", in(reg) cr4, options(nomem, nostack, preserves_flags));
    }
}

/// Disables maskable interrupts and halts the CPU indefinitely.
pub fn halt_loop() -> ! {
    // SAFETY: Executing `cli` and `hlt` in ring 0 (CPL0) is valid and safely
    // stops the current core without modifying memory state.
    unsafe {
        asm!("cli", options(nomem, nostack, preserves_flags));
        loop {
            asm!("hlt", options(nomem, nostack, preserves_flags));
        }
    }
}
