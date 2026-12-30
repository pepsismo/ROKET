use crate::arch::x86_64::idt;
use crate::arch::x86_64::port::{inb, outb};
use crate::sync::spinlock::SpinLock;

const PS2_DATA_PORT: u16 = 0x60;
const PS2_STATUS_PORT: u16 = 0x64;
const STATUS_OBF: u8 = 0x01;
const STATUS_IBF: u8 = 0x02;
const STATUS_AUX: u8 = 0x20;

const EVENT_RING_CAP: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerEventKind {
    RelX(i32),
    RelY(i32),
    Button { button: u8, pressed: bool },
    Sync,
}

#[derive(Debug, Clone, Copy)]
pub struct PointerEvent {
    pub timestamp_ns: u64,
    pub kind: PointerEventKind,
}

#[derive(Debug, Clone, Copy)]
pub struct CursorState {
    pub x: i32,
    pub y: i32,
    pub buttons: u8,
}

struct MouseState {
    pkt: [u8; 3],
    pkt_idx: u8,
    cursor: CursorState,
    ring: [PointerEvent; EVENT_RING_CAP],
    head: usize,
    len: usize,
}

impl MouseState {
    const fn new() -> Self {
        Self {
            pkt: [0; 3],
            pkt_idx: 0,
            cursor: CursorState {
                x: 320,
                y: 180,
                buttons: 0,
            },
            ring: [PointerEvent {
                timestamp_ns: 0,
                kind: PointerEventKind::Sync,
            }; EVENT_RING_CAP],
            head: 0,
            len: 0,
        }
    }

    fn push_event(&mut self, ts: u64, kind: PointerEventKind) {
        if self.len == EVENT_RING_CAP {
            self.head = (self.head + 1) % EVENT_RING_CAP;
            self.len -= 1;
        }
        let idx = (self.head + self.len) % EVENT_RING_CAP;
        self.ring[idx] = PointerEvent {
            timestamp_ns: ts,
            kind,
        };
        self.len += 1;
    }

    fn pop_event(&mut self) -> Option<PointerEvent> {
        if self.len == 0 {
            return None;
        }
        let ev = self.ring[self.head];
        self.head = (self.head + 1) % EVENT_RING_CAP;
        self.len -= 1;
        Some(ev)
    }

    fn clamp_bounds() -> (i32, i32) {
        match crate::drivers::virtio_gpu::dimensions() {
            Some((w, h)) if w > 0 && h > 0 => (w as i32 - 1, h as i32 - 1),
            _ => (639, 359),
        }
    }

    fn apply_delta_and_buttons(&mut self, dx: i32, dy: i32, new_buttons: u8, ts: u64) {
        let (max_x, max_y) = Self::clamp_bounds();
        let mut emitted = false;
        if dx != 0 {
            self.cursor.x = (self.cursor.x + dx).clamp(0, max_x);
            self.push_event(ts, PointerEventKind::RelX(dx));
            emitted = true;
        }
        if dy != 0 {
            self.cursor.y = (self.cursor.y + dy).clamp(0, max_y);
            self.push_event(ts, PointerEventKind::RelY(dy));
            emitted = true;
        }
        let diff = self.cursor.buttons ^ (new_buttons & 0x07);
        if diff != 0 {
            for bit in 0..3u8 {
                let mask = 1u8 << bit;
                if (diff & mask) != 0 {
                    let pressed = (new_buttons & mask) != 0;
                    self.push_event(
                        ts,
                        PointerEventKind::Button {
                            button: bit,
                            pressed,
                        },
                    );
                    emitted = true;
                }
            }
            self.cursor.buttons = new_buttons & 0x07;
        }
        if emitted {
            self.push_event(ts, PointerEventKind::Sync);
        }
    }

    fn feed_ps2_byte(&mut self, b: u8, ts: u64) {
        if self.pkt_idx == 0 {
            // Byte 0 of a standard PS/2 mouse packet always has bit 3 set (0x08);
            // ignore stray 0xFA ACKs or out-of-sync bytes.
            if (b & 0x08) == 0 || b == 0xFA {
                return;
            }
            self.pkt[0] = b;
            self.pkt_idx = 1;
        } else if self.pkt_idx == 1 {
            self.pkt[1] = b;
            self.pkt_idx = 2;
        } else {
            self.pkt[2] = b;
            self.pkt_idx = 0;
            let flags = self.pkt[0];
            // Discard packets with hardware X/Y overflow bits (bits 6..7).
            if (flags & 0xC0) != 0 {
                return;
            }
            let mut dx = i32::from(self.pkt[1]);
            if (flags & 0x10) != 0 {
                dx -= 256;
            }
            let mut raw_dy = i32::from(self.pkt[2]);
            if (flags & 0x20) != 0 {
                raw_dy -= 256;
            }
            // PS/2 positive Y is up; convert to top-left screen coordinates (positive Y down).
            let dy = -raw_dy;
            let buttons = flags & 0x07;
            self.apply_delta_and_buttons(dx, dy, buttons, ts);
        }
    }
}

static MOUSE_STATE: SpinLock<MouseState> = SpinLock::new(MouseState::new());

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

fn write_aux_cmd(cmd: u8) -> bool {
    if !wait_ibf_clear() {
        return false;
    }
    // SAFETY: Command 0xD4 routes the next data byte on port 0x60 to PS/2 Port 2 (aux/mouse).
    unsafe {
        outb(PS2_STATUS_PORT, 0xD4);
    }
    if !wait_ibf_clear() {
        return false;
    }
    // SAFETY: Writing mouse command byte to i8042 data port 0x60 after 0xD4 prefix.
    unsafe {
        outb(PS2_DATA_PORT, cmd);
    }
    if wait_obf_set() {
        // SAFETY: Reading expected 0xFA ACK from port 0x60.
        let _ack = unsafe { inb(PS2_DATA_PORT) };
    }
    true
}

/// Enables the i8042 auxiliary PS/2 mouse port (`IRQ12`) and starts 3-byte packet streaming.
pub fn enable_ps2_mouse() {
    let _guard = MOUSE_STATE.lock_irqsave();
    if !wait_ibf_clear() {
        return;
    }
    // SAFETY: Command 0xA8 enables the auxiliary PS/2 mouse interface on i8042.
    unsafe {
        outb(PS2_STATUS_PORT, 0xA8);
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
    // SAFETY: OBF is set in response to 0x20.
    let mut ccb = unsafe { inb(PS2_DATA_PORT) };
    // Bit 1 (0x02): enable IRQ12; clear Bit 5 (0x20): enable auxiliary mouse clock.
    ccb = (ccb | 0x02) & !0x20;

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
    // SAFETY: Writing updated CCB payload to port 0x60.
    unsafe {
        outb(PS2_DATA_PORT, ccb);
    }

    // Set default mouse parameters (0xF6) and enable data reporting (0xF4).
    let _ = write_aux_cmd(0xF6);
    let _ = write_aux_cmd(0xF4);

    // Drain any residual initialization ACK bytes so edge-triggered IRQ1/IRQ12 lines start low.
    for _ in 0..16 {
        // SAFETY: Reading i8042 status/data ports in CPL0 during single-core boot init.
        unsafe {
            if (inb(PS2_STATUS_PORT) & STATUS_OBF) == 0 {
                break;
            }
            let _ = inb(PS2_DATA_PORT);
        }
    }
}

#[inline]
fn now_ns() -> u64 {
    idt::timer_ticks().saturating_mul(10_000_000)
}

/// Pushes a single auxiliary PS/2 byte already read from port `0x60` (`STATUS_AUX != 0`).
pub fn push_aux_byte(byte: u8) {
    let ts = now_ns();
    MOUSE_STATE.lock_irqsave().feed_ps2_byte(byte, ts);
}

/// Hardware ISR callback for IOAPIC `IRQ12` (`MOUSE_VECTOR` = 44).
///
/// Routes auxiliary bytes (`STATUS_AUX != 0`) to `MOUSE_STATE` and keyboard bytes
/// (`STATUS_AUX == 0`) to `keyboard::push_scancode_from_irq` so shared port `0x60`
/// never drops bytes from either PS/2 device.
pub fn on_irq() {
    for _ in 0..16 {
        // SAFETY: Port 0x64 is the standard x86 i8042 status register (CPL0).
        let status = unsafe { inb(PS2_STATUS_PORT) };
        if (status & STATUS_OBF) == 0 {
            break;
        }
        // SAFETY: OBF is set; port 0x60 returns the buffered byte (CPL0).
        let byte = unsafe { inb(PS2_DATA_PORT) };
        if (status & STATUS_AUX) != 0 {
            push_aux_byte(byte);
        } else {
            crate::drivers::keyboard::push_scancode_from_irq(byte);
        }
    }
}

pub fn has_events() -> bool {
    MOUSE_STATE.lock_irqsave().len > 0
}

pub fn pop_event() -> Option<PointerEvent> {
    MOUSE_STATE.lock_irqsave().pop_event()
}

pub fn cursor_state() -> CursorState {
    MOUSE_STATE.lock_irqsave().cursor
}

/// Injects a synthetic pointer event record (used by writable `/dev/input/event0`
/// and headless automated UI tests), updating cursor coordinates/buttons and
/// enqueuing the event for readers.
pub fn inject_event(kind: PointerEventKind) {
    let ts = now_ns();
    let mut st = MOUSE_STATE.lock_irqsave();
    let (max_x, max_y) = MouseState::clamp_bounds();
    match kind {
        PointerEventKind::RelX(dx) => {
            st.cursor.x = (st.cursor.x + dx).clamp(0, max_x);
        }
        PointerEventKind::RelY(dy) => {
            st.cursor.y = (st.cursor.y + dy).clamp(0, max_y);
        }
        PointerEventKind::Button { button, pressed } if button < 3 => {
            let mask = 1u8 << button;
            if pressed {
                st.cursor.buttons |= mask;
            } else {
                st.cursor.buttons &= !mask;
            }
        }
        _ => {}
    }
    st.push_event(ts, kind);
}

/// Sets the pointer position from absolute coordinates (e.g. `virtio-tablet-pci`).
pub fn set_abs(x: i32, y: i32) {
    let mut st = MOUSE_STATE.lock_irqsave();
    let (max_x, max_y) = MouseState::clamp_bounds();
    st.cursor.x = x.clamp(0, max_x);
    st.cursor.y = y.clamp(0, max_y);
}

/// Adds relative pointer motion deltas (e.g. `virtio-mouse-pci`).
pub fn add_rel(dx: i32, dy: i32) {
    let mut st = MOUSE_STATE.lock_irqsave();
    let (max_x, max_y) = MouseState::clamp_bounds();
    st.cursor.x = (st.cursor.x + dx).clamp(0, max_x);
    st.cursor.y = (st.cursor.y + dy).clamp(0, max_y);
}

/// Updates a pointer button bit (`0` = left, `1` = right, `2` = middle).
pub fn set_button(button: u8, pressed: bool) {
    if button >= 3 {
        return;
    }
    let mut st = MOUSE_STATE.lock_irqsave();
    let mask = 1u8 << button;
    if pressed {
        st.cursor.buttons |= mask;
    } else {
        st.cursor.buttons &= !mask;
    }
}
