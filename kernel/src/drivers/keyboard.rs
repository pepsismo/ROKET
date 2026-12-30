use crate::arch::x86_64::port::{inb, outb};
use crate::sync::spinlock::SpinLock;

/// Neutral console line discipline shared by every personality (no ABI types).
///
/// `cooked` (default): echo on, `\r`->`\n`, one byte per `read` wakeup.
/// `raw`: no echo, no translation; multi-byte escape sequences stay queued
/// inside the keyboard driver (see `try_read_byte`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConsoleMode {
    pub raw: bool,
    pub echo: bool,
}

impl ConsoleMode {
    pub const COOKED: Self = Self { raw: false, echo: true };
}

impl Default for ConsoleMode {
    fn default() -> Self {
        Self::COOKED
    }
}

static CONSOLE_MODE: SpinLock<ConsoleMode> = SpinLock::new(ConsoleMode::COOKED);

pub fn console_get_mode() -> ConsoleMode {
    *CONSOLE_MODE.lock_irqsave()
}

pub fn console_set_mode(mode: ConsoleMode) {
    *CONSOLE_MODE.lock_irqsave() = mode;
}

/// Window size in cells derived from the VirtIO-gpu framebuffer geometry,
/// falling back to a sane 80x25 when no scanout is attached (headless tests).
pub fn console_size() -> (u16, u16) {
    crate::drivers::fb_console::size_cells()
}

/// Pushes bytes into the VT reply queue (cursor-position reports). They are
/// delivered to the next console reader ahead of physical input.
pub fn push_input_bytes(bytes: &[u8]) {
    let mut q = INPUT_QUEUE.lock_irqsave();
    for &b in bytes {
        q.push_back(b);
    }
}

const INPUT_QUEUE_CAP: usize = 256;

struct InputQueue {
    buf: [u8; INPUT_QUEUE_CAP],
    head: usize,
    len: usize,
}

impl InputQueue {
    const fn new() -> Self {
        Self { buf: [0; INPUT_QUEUE_CAP], head: 0, len: 0 }
    }

    fn push_back(&mut self, b: u8) {
        if self.len < INPUT_QUEUE_CAP {
            let idx = (self.head + self.len) % INPUT_QUEUE_CAP;
            self.buf[idx] = b;
            self.len += 1;
        }
    }

    fn pop_front(&mut self) -> Option<u8> {
        if self.len == 0 {
            return None;
        }
        let b = self.buf[self.head];
        self.head = (self.head + 1) % INPUT_QUEUE_CAP;
        self.len -= 1;
        Some(b)
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }
}

static INPUT_QUEUE: SpinLock<InputQueue> = SpinLock::new(InputQueue::new());
/// Hardware IRQ1 scancode ring populated by `on_irq` (IOAPIC vector 33).
static SCANCODE_RING: SpinLock<InputQueue> = SpinLock::new(InputQueue::new());

const PS2_DATA_PORT: u16 = 0x60;
const PS2_STATUS_PORT: u16 = 0x64;
const STATUS_OBF: u8 = 0x01;
const STATUS_IBF: u8 = 0x02;
const STATUS_AUX: u8 = 0x20;

#[inline]
fn wait_ibf_clear() -> bool {
    for _ in 0..16_384u32 {
        // SAFETY: Port 0x64 is the standard x86 i8042 status register (CPL0).
        if (unsafe { inb(PS2_STATUS_PORT) } & STATUS_IBF) == 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

#[inline]
fn wait_obf_set() -> bool {
    for _ in 0..16_384u32 {
        // SAFETY: Port 0x64 is the standard x86 i8042 status register (CPL0).
        if (unsafe { inb(PS2_STATUS_PORT) } & STATUS_OBF) != 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

/// Drains any stale firmware scancodes from port `0x60` and enables Port 1
/// `IRQ1` + Scancode Set 1 translation in the i8042 Controller Configuration Byte
/// so edge-triggered IOAPIC GSI 1 interrupts fire reliably under UEFI/OVMF.
pub fn enable_ps2_irq() {
    let _sc = SCANCODE_RING.lock_irqsave();
    // Drain stale OVMF bytes so i8042 lowers IRQ1 before unmasking edges.
    for _ in 0..32 {
        // SAFETY: Reading i8042 status/data ports (0x64/0x60) in CPL0 is safe.
        unsafe {
            if (inb(PS2_STATUS_PORT) & STATUS_OBF) == 0 {
                break;
            }
            let _ = inb(PS2_DATA_PORT);
        }
    }

    if !wait_ibf_clear() {
        return;
    }
    // SAFETY: Command 0x20 reads the i8042 Controller Configuration Byte.
    unsafe {
        outb(PS2_STATUS_PORT, 0x20);
    }
    if !wait_obf_set() {
        return;
    }
    // SAFETY: OBF is set in response to command 0x20.
    let mut ccb = unsafe { inb(PS2_DATA_PORT) };
    // Bit 0: Port 1 IRQ1 enable; Bit 6: Scancode Set 1 translation; clear Bit 4 (Port 1 clock disable).
    ccb = (ccb | 0x01 | 0x40) & !0x10;

    if !wait_ibf_clear() {
        return;
    }
    // SAFETY: Command 0x60 writes the updated i8042 Controller Configuration Byte.
    unsafe {
        outb(PS2_STATUS_PORT, 0x60);
    }
    if !wait_ibf_clear() {
        return;
    }
    // SAFETY: IBF is clear; writing CCB payload to data port 0x60.
    unsafe {
        outb(PS2_DATA_PORT, ccb);
    }
}

/// Enqueues a single keyboard scancode read from port `0x60` (`STATUS_AUX == 0`).
pub fn push_scancode_from_irq(scancode: u8) {
    SCANCODE_RING.lock_irqsave().push_back(scancode);
}

/// Hardware ISR callback for IOAPIC `IRQ1` (`KEYBOARD_VECTOR` = 33).
///
/// Must never allocate on the heap or block: drains ready bytes from i8042 port
/// `0x60`, routing keyboard scancodes (`STATUS_AUX == 0`) into `SCANCODE_RING`
/// and auxiliary mouse bytes (`STATUS_AUX != 0`) into `drivers::mouse`.
pub fn on_irq() {
    for _ in 0..16 {
        // SAFETY: Port 0x64 is the standard x86 i8042 status register (CPL0).
        let status = unsafe { inb(PS2_STATUS_PORT) };
        if (status & STATUS_OBF) == 0 {
            break;
        }
        // SAFETY: OBF is set; port 0x60 returns the buffered byte (CPL0).
        let byte = unsafe { inb(PS2_DATA_PORT) };
        if (status & STATUS_AUX) == 0 {
            push_scancode_from_irq(byte);
        } else {
            crate::drivers::mouse::push_aux_byte(byte);
        }
    }
}

struct KeyboardState {
    left_shift: bool,
    right_shift: bool,
    caps_lock: bool,
    ctrl: bool,
    alt: bool,
    extended: bool,
    /// Pending bytes of a multi-byte escape sequence being delivered.
    esc_buf: [u8; 8],
    esc_len: u8,
    esc_pos: u8,
}

impl KeyboardState {
    const fn new() -> Self {
        Self {
            left_shift: false,
            right_shift: false,
            caps_lock: false,
            ctrl: false,
            alt: false,
            extended: false,
            esc_buf: [0; 8],
            esc_len: 0,
            esc_pos: 0,
        }
    }

    fn shift_active(&self) -> bool {
        self.left_shift || self.right_shift
    }

    fn has_pending_escape(&self) -> bool {
        self.esc_pos < self.esc_len
    }
}

static KEYBOARD: SpinLock<KeyboardState> = SpinLock::new(KeyboardState::new());

fn queue_escape(state: &mut KeyboardState, seq: &[u8]) -> Option<u8> {
    state.esc_buf[..seq.len()].copy_from_slice(seq);
    state.esc_len = seq.len() as u8;
    state.esc_pos = 0;
    pop_escape(state)
}

fn pop_escape(state: &mut KeyboardState) -> Option<u8> {
    if state.esc_pos < state.esc_len {
        let b = state.esc_buf[state.esc_pos as usize];
        state.esc_pos += 1;
        if state.esc_pos >= state.esc_len {
            state.esc_len = 0;
            state.esc_pos = 0;
        }
        Some(b)
    } else {
        None
    }
}

/// Immediate byte (from the VT reply queue) without touching hardware.
pub fn try_read_injected_byte() -> Option<u8> {
    INPUT_QUEUE.lock_irqsave().pop_front()
}

/// Clears any synthetic/injected input bytes and pending multi-byte escape sequence.
pub fn clear_pending_input() {
    INPUT_QUEUE.lock_irqsave().clear();
    SCANCODE_RING.lock_irqsave().clear();
    let mut kb = KEYBOARD.lock_irqsave();
    kb.esc_len = 0;
    kb.esc_pos = 0;
}

pub fn has_input() -> bool {
    if !INPUT_QUEUE.lock_irqsave().is_empty() {
        return true;
    }
    if !SCANCODE_RING.lock_irqsave().is_empty() {
        return true;
    }
    if KEYBOARD.lock_irqsave().has_pending_escape() {
        return true;
    }
    // SAFETY: Port 0x64 is the standard x86 i8042 keyboard status register (CPL0).
    let status = unsafe { inb(PS2_STATUS_PORT) };
    (status & STATUS_OBF) != 0 && (status & STATUS_AUX) == 0
}

#[inline]
fn pop_next_scancode() -> Option<u8> {
    if let Some(sc) = SCANCODE_RING.lock_irqsave().pop_front() {
        return Some(sc);
    }
    for _ in 0..8 {
        // SAFETY: Port 0x64 is the standard x86 i8042 keyboard status register (CPL0).
        let status = unsafe { inb(PS2_STATUS_PORT) };
        if (status & STATUS_OBF) == 0 {
            return None;
        }
        // SAFETY: Output buffer is full; port 0x60 returns the next scancode byte (CPL0).
        let scancode = unsafe { inb(PS2_DATA_PORT) };
        if (status & STATUS_AUX) == 0 {
            return Some(scancode);
        }
    }
    None
}

/// Polls the i8042 PS/2 keyboard controller for a decoded ASCII byte (Scancode Set 1).
/// In raw mode, arrows/Home/End/Del/PgUp/PgDn/F-keys become xterm escape
/// sequences and Ctrl+letter becomes `0x01..=0x1A`; in cooked mode the legacy
/// single-byte behaviour is preserved.
pub fn try_read_byte() -> Option<u8> {
    if let Some(b) = try_read_injected_byte() {
        return Some(b);
    }
    let raw_mode = console_get_mode().raw;
    let mut state = KEYBOARD.lock_irqsave();

    if let Some(b) = pop_escape(&mut state) {
        return Some(b);
    }

    for _ in 0..16 {
        let Some(scancode) = pop_next_scancode() else {
            return None;
        };

        if scancode == 0xE0 {
            state.extended = true;
            continue;
        }

        if state.extended {
            state.extended = false;
            if (scancode & 0x80) != 0 {
                match scancode & 0x7F {
                    0x1D => state.ctrl = false, // Right Ctrl release
                    0x38 => state.alt = false,  // Right Alt release
                    _ => {}
                }
                continue;
            }
            match scancode {
                0x1D => {
                    state.ctrl = true; // Right Ctrl press
                    continue;
                }
                0x38 => {
                    state.alt = true; // Right Alt press
                    continue;
                }
                _ => {}
            }
            if raw_mode {
                // xterm: extended arrows/Home/End/Del/PgUp/PgDn.
                let seq: Option<&[u8]> = match scancode {
                    0x48 => Some(b"\x1b[A"),        // Up
                    0x50 => Some(b"\x1b[B"),        // Down
                    0x4D => Some(b"\x1b[C"),        // Right
                    0x4B => Some(b"\x1b[D"),        // Left
                    0x47 => Some(b"\x1b[H"),        // Home
                    0x4F => Some(b"\x1b[F"),        // End
                    0x53 => Some(b"\x1b[3~"),       // Del
                    0x49 => Some(b"\x1b[5~"),       // PgUp
                    0x51 => Some(b"\x1b[6~"),       // PgDn
                    0x1C => return Some(b'\r'),     // keypad Enter
                    0x35 => Some(b"/"),             // keypad /
                    _ => None,
                };
                if let Some(seq) = seq {
                    return queue_escape(&mut state, seq);
                }
                continue;
            }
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
                0x1D => state.ctrl = false,
                0x38 => state.alt = false,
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
            0x1D => {
                state.ctrl = true;
                continue;
            }
            0x38 => {
                state.alt = true;
                continue;
            }
            _ => {}
        }

        if state.ctrl {
            if let Some(code) = ctrl_code(scancode) {
                if raw_mode && state.alt {
                    return queue_escape(&mut state, &[0x1B, code]);
                }
                return Some(code);
            }
            continue;
        }

        if raw_mode {
            // F1..F10 (non-extended scancodes) and Esc key.
            let fseq: Option<&[u8]> = match scancode {
                0x3B => Some(b"\x1bOP"),  // F1
                0x3C => Some(b"\x1bOQ"),  // F2
                0x3D => Some(b"\x1bOR"),  // F3
                0x3E => Some(b"\x1bOS"),  // F4
                0x3F => Some(b"\x1b[15~"), // F5
                0x40 => Some(b"\x1b[17~"), // F6
                0x41 => Some(b"\x1b[18~"), // F7
                0x42 => Some(b"\x1b[19~"), // F8
                0x43 => Some(b"\x1b[20~"), // F9
                0x44 => Some(b"\x1b[21~"), // F10
                0x01 => Some(b"\x1b"),    // Esc
                _ => None,
            };
            if let Some(seq) = fseq {
                if state.alt && seq.len() < state.esc_buf.len() {
                    let mut prefixed = [0u8; 8];
                    prefixed[0] = 0x1B;
                    prefixed[1..1 + seq.len()].copy_from_slice(seq);
                    return queue_escape(&mut state, &prefixed[..1 + seq.len()]);
                }
                return queue_escape(&mut state, seq);
            }
        }

        if let Some(ch) = translate_scancode(scancode, state.shift_active(), state.caps_lock) {
            if raw_mode && state.alt && ch != b'\n' {
                return queue_escape(&mut state, &[0x1B, ch]);
            }
            return Some(ch);
        }
    }

    None
}

fn ctrl_code(scancode: u8) -> Option<u8> {
    // Ctrl+letter -> 0x01..=0x1A (letter rows use the same scancodes as translate).
    let base = translate_scancode(scancode, false, false)?;
    if (b'a'..=b'z').contains(&base) {
        Some(base - b'a' + 1)
    } else {
        match base {
            b'[' => Some(0x1B),
            b'\\' => Some(0x1C),
            b']' => Some(0x1D),
            b'^' => Some(0x1E),
            b'_' => Some(0x1F),
            b' ' => Some(0),
            _ => None,
        }
    }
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
