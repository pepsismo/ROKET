use core::fmt::{self, Write};

use crate::arch::x86_64::port::{inb, outb};
use crate::sync::spinlock::SpinLock;

const COM1_PORT: u16 = 0x3F8;
const TX_SPIN_LIMIT: usize = 100_000;

/// Minimal 16550 UART driver on x86_64 COM1 (`0x3F8`).
pub struct SerialPort {
    base: u16,
    initialized: bool,
}

impl SerialPort {
    pub const fn new(base: u16) -> Self {
        Self {
            base,
            initialized: false,
        }
    }

    pub fn init(&mut self) {
        // SAFETY: Configuring the standard PC COM1 16550 UART registers (base + 0..=4)
        // in CPL0 is valid on x86_64 platforms and QEMU q35/pc machines.
        unsafe {
            outb(self.base + 1, 0x00); // Disable interrupts
            outb(self.base + 3, 0x80); // Enable DLAB (set baud rate divisor)
            outb(self.base, 0x01); // Divisor low byte: 115200 baud
            outb(self.base + 1, 0x00); // Divisor high byte
            outb(self.base + 3, 0x03); // 8 bits, no parity, one stop bit (8N1)
            outb(self.base + 2, 0xC7); // Enable FIFO, clear them, 14-byte threshold
            outb(self.base + 4, 0x0B); // IRQs enabled, RTS/DSR set
        }
        self.initialized = true;
    }

    fn is_transmit_empty(&self) -> bool {
        // SAFETY: Reading Line Status Register (base + 5) of COM1 is a side-effect-free
        // status query in CPL0.
        unsafe { (inb(self.base + 5) & 0x20) != 0 }
    }

    /// Non-destructive readiness check (LSR data-ready bit only).
    pub fn has_byte(&self) -> bool {
        // SAFETY: Reading COM1 LSR (base + 5) is side-effect-free.
        unsafe { (inb(self.base + 5) & 0x01) != 0 }
    }

    pub fn try_read_byte(&self) -> Option<u8> {
        // SAFETY: Reading COM1 LSR (base + 5) and RBR (base + 0) when DR (bit 0)
        // is set is valid in CPL0.
        unsafe {
            if (inb(self.base + 5) & 0x01) != 0 {
                Some(inb(self.base))
            } else {
                None
            }
        }
    }

    pub fn write_byte(&mut self, byte: u8) {
        if !self.initialized {
            self.init();
        }
        for _ in 0..TX_SPIN_LIMIT {
            if self.is_transmit_empty() {
                break;
            }
            core::hint::spin_loop();
        }
        // SAFETY: Writing a byte to the COM1 Transmit Holding Register (base + 0)
        // in CPL0 transmits one character over serial.
        unsafe {
            outb(self.base, byte);
        }
    }
}

impl Write for SerialPort {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for &b in s.as_bytes() {
            if b == b'\n' {
                self.write_byte(b'\r');
            }
            self.write_byte(b);
        }
        Ok(())
    }
}

pub static COM1: SpinLock<SerialPort> = SpinLock::new(SerialPort::new(COM1_PORT));

pub fn init() {
    COM1.lock().init();
}

pub fn _print(args: fmt::Arguments<'_>) {
    let mut serial = COM1.lock();
    let _ = serial.write_fmt(args);
}

/// Emergency panic writer that unlocks COM1 if it was held by the panicking path.
pub fn panic_print(args: fmt::Arguments<'_>) {
    // SAFETY: Called exclusively from the unrecoverable kernel panic handler
    // after interrupts are disabled or execution is terminating.
    unsafe {
        COM1.force_unlock();
    }
    let mut serial = COM1.lock();
    let _ = serial.write_fmt(args);
}

#[macro_export]
macro_rules! serial_print {
    ($($arg:tt)*) => {
        $crate::drivers::serial::_print(core::format_args!($($arg)*))
    };
}

#[macro_export]
macro_rules! serial_println {
    () => {
        $crate::serial_print!("\n")
    };
    ($fmt:expr $(, $($arg:tt)*)?) => {
        $crate::serial_print!(concat!($fmt, "\n") $(, $($arg)*)?)
    };
}
