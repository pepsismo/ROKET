use crate::arch::x86_64::port::outb;

const ISA_DEBUG_EXIT_PORT: u16 = 0xF4;

/// QEMU `isa-debug-exit` returns `(code << 1) | 1` as the host process status.
/// - `0x10` => host exit code 33 (boot/test success)
/// - `0x11` => host exit code 35 (boot/test failure)
#[repr(u8)]
pub enum QemuExitCode {
    Success = 0x10,
    Failure = 0x11,
}

/// Signals QEMU `isa-debug-exit` if present; harmless no-op otherwise.
pub fn exit(code: QemuExitCode) {
    // SAFETY: Writing to I/O port 0xF4 in CPL0 triggers QEMU's `isa-debug-exit`
    // device when configured (`-device isa-debug-exit,iobase=0xf4,iosize=0x04`).
    unsafe {
        outb(ISA_DEBUG_EXIT_PORT, code as u8);
    }
}
