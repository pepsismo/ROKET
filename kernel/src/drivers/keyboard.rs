use crate::arch::x86_64::port::inb;
use crate::sync::spinlock::SpinLock;

const PS2_DATA_PORT: u16 = 0x60;
const PS2_STATUS_PORT: u16 = 0x64;
const STATUS_OBF: u8 = 0x01;
const STATUS_AUX: u8 = 0x20;

struct KeyboardState {
    left_shift: bool,
    right_shift: bool,
    caps_lock: bool,
    extended: bool,
}

impl KeyboardState {
    const fn new() -> Self {
        Self {
            left_shift: false,
            right_shift: false,
            caps_lock: false,
            extended: false,
        }
    }

    fn shift_active(&self) -> bool {
        self.left_shift || self.right_shift
    }
}

static KEYBOARD: SpinLock<KeyboardState> = SpinLock::new(KeyboardState::new());

/// Polls the i8042 PS/2 keyboard controller for a decoded ASCII byte (Scancode Set 1).
pub fn try_read_byte() -> Option<u8> {
    let mut state = KEYBOARD.lock_irqsave();

    for _ in 0..16 {
        // SAFETY: Port 0x64 is the standard x86 i8042 keyboard status register (CPL0).
        let status = unsafe { inb(PS2_STATUS_PORT) };
        if (status & STATUS_OBF) == 0 {
            return None;
        }
        // SAFETY: Output buffer is full; port 0x60 returns the next scancode byte (CPL0).
        let scancode = unsafe { inb(PS2_DATA_PORT) };
        if (status & STATUS_AUX) != 0 {
            // Discard PS/2 mouse packets.
            continue;
        }

        if scancode == 0xE0 {
            state.extended = true;
            continue;
        }

        if state.extended {
            state.extended = false;
            // Handle numeric keypad Enter / Slash if sent as extended scancodes.
            if scancode == 0x1C {
                return Some(b'\n');
            }
            if scancode == 0x35 {
                return Some(b'/');
            }
            continue;
        }

        // Key release (break code)
        if (scancode & 0x80) != 0 {
            match scancode & 0x7F {
                0x2A => state.left_shift = false,
                0x36 => state.right_shift = false,
                _ => {}
            }
            continue;
        }

        // Key press (make code)
        match scancode {
            0x2A => {
                state.left_shift = true;
                continue;
            }
            0x36 => {
                state.right_shift = true;
                continue;
            }
            0x3A => {
                state.caps_lock = !state.caps_lock;
                continue;
            }
            _ => {}
        }

        if let Some(ch) = translate_scancode(scancode, state.shift_active(), state.caps_lock) {
            return Some(ch);
        }
    }

    None
}

fn translate_scancode(sc: u8, shift: bool, caps: bool) -> Option<u8> {
    let ch = match sc {
        0x02 => if shift { b'!' } else { b'1' },
        0x03 => if shift { b'@' } else { b'2' },
        0x04 => if shift { b'#' } else { b'3' },
        0x05 => if shift { b'$' } else { b'4' },
        0x06 => if shift { b'%' } else { b'5' },
        0x07 => if shift { b'^' } else { b'6' },
        0x08 => if shift { b'&' } else { b'7' },
        0x09 => if shift { b'*' } else { b'8' },
        0x0A => if shift { b'(' } else { b'9' },
        0x0B => if shift { b')' } else { b'0' },
        0x0C => if shift { b'_' } else { b'-' },
        0x0D => if shift { b'+' } else { b'=' },
        0x0E => 0x08, // Backspace
        0x0F => b'\t',
        0x10 => letter(b'q', shift, caps),
        0x11 => letter(b'w', shift, caps),
        0x12 => letter(b'e', shift, caps),
        0x13 => letter(b'r', shift, caps),
        0x14 => letter(b't', shift, caps),
        0x15 => letter(b'y', shift, caps),
        0x16 => letter(b'u', shift, caps),
        0x17 => letter(b'i', shift, caps),
        0x18 => letter(b'o', shift, caps),
        0x19 => letter(b'p', shift, caps),
        0x1A => if shift { b'{' } else { b'[' },
        0x1B => if shift { b'}' } else { b']' },
        0x1C => b'\n',
        0x1E => letter(b'a', shift, caps),
        0x1F => letter(b's', shift, caps),
        0x20 => letter(b'd', shift, caps),
        0x21 => letter(b'f', shift, caps),
        0x22 => letter(b'g', shift, caps),
        0x23 => letter(b'h', shift, caps),
        0x24 => letter(b'j', shift, caps),
        0x25 => letter(b'k', shift, caps),
        0x26 => letter(b'l', shift, caps),
        0x27 => if shift { b':' } else { b';' },
        0x28 => if shift { b'"' } else { b'\'' },
        0x29 => if shift { b'~' } else { b'`' },
        0x2B => if shift { b'|' } else { b'\\' },
        0x2C => letter(b'z', shift, caps),
        0x2D => letter(b'x', shift, caps),
        0x2E => letter(b'c', shift, caps),
        0x2F => letter(b'v', shift, caps),
        0x30 => letter(b'b', shift, caps),
        0x31 => letter(b'n', shift, caps),
        0x32 => letter(b'm', shift, caps),
        0x33 => if shift { b'<' } else { b',' },
        0x34 => if shift { b'>' } else { b'.' },
        0x35 => if shift { b'?' } else { b'/' },
        0x39 => b' ',
        _ => return None,
    };
    Some(ch)
}

fn letter(lower: u8, shift: bool, caps: bool) -> u8 {
    if shift ^ caps {
        lower - b'a' + b'A'
    } else {
        lower
    }
}
