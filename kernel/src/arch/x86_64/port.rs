use core::arch::asm;

/// Reads a single byte from an x86_64 I/O port.
///
/// # Safety
/// The caller must guarantee that reading from `port` is valid in CPL0 and does
/// not cause undefined hardware side effects on the current platform.
#[inline]
pub unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    // SAFETY: Caller guarantees `port` is valid for byte input in ring 0.
    unsafe {
        asm!(
            "in al, dx",
            in("dx") port,
            out("al") value,
            options(nomem, nostack, preserves_flags),
        );
    }
    value
}

/// Writes a single byte to an x86_64 I/O port.
///
/// # Safety
/// The caller must guarantee that writing `value` to `port` is valid in CPL0
/// and targets the intended hardware device register.
#[inline]
pub unsafe fn outb(port: u16, value: u8) {
    // SAFETY: Caller guarantees `port` and `value` are valid for byte output in ring 0.
    unsafe {
        asm!(
            "out dx, al",
            in("dx") port,
            in("al") value,
            options(nomem, nostack, preserves_flags),
        );
    }
}

/// Reads a 32-bit word from an x86_64 I/O port.
///
/// # Safety
/// The caller must guarantee that reading from `port` is valid in CPL0.
#[inline]
pub unsafe fn inl(port: u16) -> u32 {
    let value: u32;
    // SAFETY: Caller guarantees `port` is valid for 32-bit input in ring 0.
    unsafe {
        asm!(
            "in eax, dx",
            in("dx") port,
            out("eax") value,
            options(nomem, nostack, preserves_flags),
        );
    }
    value
}

/// Writes a 32-bit word to an x86_64 I/O port.
///
/// # Safety
/// The caller must guarantee that writing `value` to `port` is valid in CPL0.
#[inline]
pub unsafe fn outl(port: u16, value: u32) {
    // SAFETY: Caller guarantees `port` and `value` are valid for 32-bit output in ring 0.
    unsafe {
        asm!(
            "out dx, eax",
            in("dx") port,
            in("eax") value,
            options(nomem, nostack, preserves_flags),
        );
    }
}
