use core::hint::spin_loop;
use core::mem::{offset_of, size_of};
use core::sync::atomic::{AtomicBool, Ordering};

use crate::SyscallHost;

pub const SCREEN_HDC: u64 = 0x0001_0001;
pub const WINDOW_HDC_PREFIX: u64 = 0x0003_0000;
const HWND_PREFIX: u64 = 0x0002_0000;

const MAX_PROC_SLOTS: usize = 8;
const MAX_CLASSES: usize = 8;
const MAX_WINDOWS: usize = 8;
const MSG_QUEUE_CAP: usize = 32;

const WM_CREATE: u32 = 0x0001;
const WM_DESTROY: u32 = 0x0002;
const WM_SIZE: u32 = 0x0005;
const WM_PAINT: u32 = 0x000F;
const WM_CLOSE: u32 = 0x0010;
const WM_QUIT: u32 = 0x0012;
const WM_SHOWWINDOW: u32 = 0x0018;
const WM_KEYDOWN: u32 = 0x0100;
const WM_CHAR: u32 = 0x0102;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_RBUTTONDOWN: u32 = 0x0204;
const WM_RBUTTONUP: u32 = 0x0205;

const WS_VISIBLE: u32 = 0x1000_0000;
const WS_POPUP: u32 = 0x8000_0000;
const CW_USEDEFAULT: i32 = i32::MIN;
const PM_REMOVE: u32 = 0x0001;

const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
const ERROR_CLASS_DOES_NOT_EXIST: u32 = 1411;

const TITLE_BAR_H: i32 = 22;
const BORDER_W: i32 = 3;

#[repr(C)]
#[derive(Clone, Copy)]
struct WinPoint {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WinRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WndClassExA64 {
    cb_size: u32,
    style: u32,
    lpfn_wnd_proc: u64,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: u64,
    h_icon: u64,
    h_cursor: u64,
    hbr_background: u64,
    lpsz_menu_name: u64,
    lpsz_class_name: u64,
    h_icon_sm: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WinMsg64 {
    hwnd: u64,
    message: u32,
    _pad0: u32,
    w_param: u64,
    l_param: u64,
    time: u32,
    pt: WinPoint,
    _pad1: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PaintStruct64 {
    hdc: u64,
    f_erase: i32,
    rc_paint: WinRect,
    f_restore: i32,
    f_inc_update: i32,
    rgb_reserved: [u8; 32],
    _pad: u32,
}

const _: () = assert!(size_of::<WndClassExA64>() == 80);
const _: () = assert!(offset_of!(WndClassExA64, lpfn_wnd_proc) == 8);
const _: () = assert!(offset_of!(WndClassExA64, hbr_background) == 48);
const _: () = assert!(offset_of!(WndClassExA64, lpsz_class_name) == 64);

const _: () = assert!(size_of::<WinMsg64>() == 48);
const _: () = assert!(offset_of!(WinMsg64, message) == 8);
const _: () = assert!(offset_of!(WinMsg64, w_param) == 16);
const _: () = assert!(offset_of!(WinMsg64, l_param) == 24);
const _: () = assert!(offset_of!(WinMsg64, time) == 32);
const _: () = assert!(offset_of!(WinMsg64, pt) == 36);

const _: () = assert!(size_of::<PaintStruct64>() == 72);
const _: () = assert!(offset_of!(PaintStruct64, f_erase) == 8);
const _: () = assert!(offset_of!(PaintStruct64, rc_paint) == 12);

#[derive(Clone, Copy)]
struct RegisteredClass {
    in_use: bool,
    atom: u16,
    name: [u8; 48],
    name_len: usize,
    wnd_proc: u64,
    bg_rgb: u32,
}

impl RegisteredClass {
    const fn empty() -> Self {
        Self {
            in_use: false,
            atom: 0,
            name: [0; 48],
            name_len: 0,
            wnd_proc: 0,
            bg_rgb: 0x00F2_F5FA,
        }
    }
}

#[derive(Clone, Copy)]
struct WindowRecord {
    in_use: bool,
    hwnd: u64,
    wnd_proc: u64,
    bg_rgb: u32,
    title: [u8; 64],
    title_len: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    visible: bool,
    borderless: bool,
    dirty_paint: bool,
    surface_id: u32,
}

impl WindowRecord {
    const fn empty() -> Self {
        Self {
            in_use: false,
            hwnd: 0,
            wnd_proc: 0,
            bg_rgb: 0x00F2_F5FA,
            title: [0; 64],
            title_len: 0,
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            visible: false,
            borderless: false,
            dirty_paint: false,
            surface_id: 0,
        }
    }

    #[inline]
    fn client_origin(&self) -> (i32, i32) {
        if self.borderless {
            (self.x, self.y)
        } else {
            (self.x + BORDER_W, self.y + TITLE_BAR_H + BORDER_W)
        }
    }

    #[inline]
    fn client_size(&self) -> (i32, i32) {
        if self.borderless {
            (self.w.max(1), self.h.max(1))
        } else {
            (
                (self.w - BORDER_W * 2).max(1),
                (self.h - TITLE_BAR_H - BORDER_W * 2).max(1),
            )
        }
    }
}

#[derive(Clone, Copy)]
struct QueuedMsg {
    hwnd: u64,
    message: u32,
    w_param: u64,
    l_param: u64,
    time: u32,
    pt_x: i32,
    pt_y: i32,
}

impl QueuedMsg {
    const fn zero() -> Self {
        Self {
            hwnd: 0,
            message: 0,
            w_param: 0,
            l_param: 0,
            time: 0,
            pt_x: 0,
            pt_y: 0,
        }
    }
}

#[derive(Clone, Copy)]
struct ProcGuiState {
    pid: u64,
    classes: [RegisteredClass; MAX_CLASSES],
    windows: [WindowRecord; MAX_WINDOWS],
    queue: [QueuedMsg; MSG_QUEUE_CAP],
    q_head: usize,
    q_len: usize,
    last_mouse_x: i32,
    last_mouse_y: i32,
    last_mouse_btns: u8,
    mouse_seeded: bool,
}

impl ProcGuiState {
    const fn empty() -> Self {
        Self {
            pid: 0,
            classes: [RegisteredClass::empty(); MAX_CLASSES],
            windows: [WindowRecord::empty(); MAX_WINDOWS],
            queue: [QueuedMsg::zero(); MSG_QUEUE_CAP],
            q_head: 0,
            q_len: 0,
            last_mouse_x: 0,
            last_mouse_y: 0,
            last_mouse_btns: 0,
            mouse_seeded: false,
        }
    }

    fn enqueue(&mut self, msg: QueuedMsg) -> bool {
        if self.q_len >= MSG_QUEUE_CAP {
            return false;
        }
        let idx = (self.q_head + self.q_len) % MSG_QUEUE_CAP;
        self.queue[idx] = msg;
        self.q_len += 1;
        true
    }

    fn peek(&mut self, filter_hwnd: u64, min_msg: u32, max_msg: u32, remove: bool) -> Option<QueuedMsg> {
        for off in 0..self.q_len {
            let idx = (self.q_head + off) % MSG_QUEUE_CAP;
            let m = self.queue[idx];
            if filter_hwnd != 0 && m.hwnd != 0 && m.hwnd != filter_hwnd {
                continue;
            }
            if (min_msg != 0 || max_msg != 0) && (m.message < min_msg || m.message > max_msg) {
                continue;
            }
            if remove {
                let mut cur = off;
                while cur > 0 {
                    let dst_i = (self.q_head + cur) % MSG_QUEUE_CAP;
                    let src_i = (self.q_head + cur - 1) % MSG_QUEUE_CAP;
                    self.queue[dst_i] = self.queue[src_i];
                    cur -= 1;
                }
                self.q_head = (self.q_head + 1) % MSG_QUEUE_CAP;
                self.q_len -= 1;
            }
            return Some(m);
        }
        None
    }
}

struct GuiTable {
    procs: [ProcGuiState; MAX_PROC_SLOTS],
    next_evict: usize,
}

static GUI_LOCK: AtomicBool = AtomicBool::new(false);
static mut GUI_TABLE: GuiTable = GuiTable {
    procs: [ProcGuiState::empty(); MAX_PROC_SLOTS],
    next_evict: 0,
};

fn with_gui_table<R>(f: impl FnOnce(&mut GuiTable) -> R) -> R {
    while GUI_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        spin_loop();
    }
    // SAFETY: `GUI_LOCK` provides mutual exclusion over `GUI_TABLE`.
    let res = unsafe { f(&mut *(&raw mut GUI_TABLE)) };
    GUI_LOCK.store(false, Ordering::Release);
    res
}

fn ensure_proc_slot(tbl: &mut GuiTable, pid: u64) -> usize {
    for i in 0..MAX_PROC_SLOTS {
        if tbl.procs[i].pid == pid {
            return i;
        }
    }
    for i in 0..MAX_PROC_SLOTS {
        if tbl.procs[i].pid == 0 {
            tbl.procs[i] = ProcGuiState::empty();
            tbl.procs[i].pid = pid;
            return i;
        }
    }
    let idx = tbl.next_evict % MAX_PROC_SLOTS;
    tbl.next_evict = tbl.next_evict.wrapping_add(1);
    tbl.procs[idx] = ProcGuiState::empty();
    tbl.procs[idx].pid = pid;
    idx
}

fn set_last_error(ops: &dyn SyscallHost, code: u32) {
    let teb = ops.current_teb_base();
    if teb != 0 {
        let _ = ops.copy_to_user(teb.wrapping_add(0x68), &code.to_le_bytes());
    }
}

fn read_cstr(ops: &dyn SyscallHost, ptr: u64, out: &mut [u8]) -> Option<usize> {
    if ptr == 0 {
        return Some(0);
    }
    let mut n = 0usize;
    while n < out.len() {
        let mut b = [0u8; 1];
        ops.copy_from_user(&mut b, ptr.checked_add(n as u64)?).ok()?;
        if b[0] == 0 {
            return Some(n);
        }
        out[n] = b[0];
        n += 1;
    }
    Some(out.len())
}

fn decode_brush_rgb(brush: u64) -> u32 {
    if (brush & 0x8000_0000) != 0 {
        let c = (brush as u32) & 0x00FF_FFFF;
        let r = c & 0xFF;
        let g = (c >> 8) & 0xFF;
        let b = (c >> 16) & 0xFF;
        (r << 16) | (g << 8) | b
    } else {
        // Standard Win32 COLOR_WINDOW+1 / default light slate background
        0x00F2_F5FA
    }
}

fn paint_window_chrome(ops: &dyn SyscallHost, win: &WindowRecord) {
    if !win.visible || win.w <= 0 || win.h <= 0 {
        return;
    }
    let ux = win.x.max(0) as u32;
    let uy = win.y.max(0) as u32;
    let uw = win.w as u32;
    let uh = win.h as u32;
    if win.borderless {
        let _ = ops.draw_rect(ux, uy, uw, uh, win.bg_rgb);
        return;
    }
    // Outer frame
    let _ = ops.draw_rect(ux, uy, uw, uh, 0x00CBD5E1);
    // Title bar
    if win.w > BORDER_W * 2 && win.h > TITLE_BAR_H {
        let tb_x = (win.x + BORDER_W).max(0) as u32;
        let tb_y = (win.y + BORDER_W).max(0) as u32;
        let tb_w = (win.w - BORDER_W * 2) as u32;
        let _ = ops.draw_rect(tb_x, tb_y, tb_w, (TITLE_BAR_H - BORDER_W) as u32, 0x000058B4);
        // Close button
        if tb_w > 20 {
            let _ = ops.draw_rect(tb_x + tb_w - 16, tb_y + 3, 12, 12, 0x00DC3C3C);
        }
        if win.title_len > 0 {
            let _ = ops.draw_text(
                tb_x + 6,
                tb_y + 5,
                &win.title[..win.title_len],
                0x00FF_FFFF,
                None,
            );
        }
        let (cx, cy) = win.client_origin();
        let (cw, ch) = win.client_size();
        let _ = ops.draw_rect(cx.max(0) as u32, cy.max(0) as u32, cw as u32, ch as u32, win.bg_rgb);
    }
}

#[inline]
fn make_lparam_xy(x: i32, y: i32) -> u64 {
    let lx = (x as i16 as u16) as u64;
    let ly = (y as i16 as u16) as u64;
    lx | (ly << 16)
}

/// Resolves an `HDC` into its backing compositor `surface_id`, if any.
pub fn resolve_hdc_surface_id(ops: &dyn SyscallHost, hdc: u64) -> Option<u32> {
    let low = hdc & 0xFFFF_FFFF;
    if (low & 0xFFFF_0000) == WINDOW_HDC_PREFIX {
        let slot = (low & 0xFFFF) as usize;
        if slot >= MAX_WINDOWS {
            return None;
        }
        let pid = ops.current_pid();
        return with_gui_table(|tbl| {
            let p_idx = ensure_proc_slot(tbl, pid);
            let win = &tbl.procs[p_idx].windows[slot];
            if win.in_use && win.surface_id != 0 {
                Some(win.surface_id)
            } else {
                None
            }
        });
    }
    None
}

/// Returns `true` when `hdc` refers to a borderless (`WS_POPUP`) window.
fn is_hdc_borderless(ops: &dyn SyscallHost, hdc: u64) -> bool {
    let low = hdc & 0xFFFF_FFFF;
    if (low & 0xFFFF_0000) != WINDOW_HDC_PREFIX {
        return false;
    }
    let slot = (low & 0xFFFF) as usize;
    if slot >= MAX_WINDOWS {
        return false;
    }
    let pid = ops.current_pid();
    with_gui_table(|tbl| {
        let p_idx = ensure_proc_slot(tbl, pid);
        let win = &tbl.procs[p_idx].windows[slot];
        win.in_use && win.borderless
    })
}

/// Resolves an `HDC` (`SCREEN_HDC` or `WINDOW_HDC_PREFIX | slot`) into `(valid, origin_x, origin_y)`.
pub fn resolve_hdc_origin(ops: &dyn SyscallHost, hdc: u64) -> Option<(i32, i32)> {
    let low = hdc & 0xFFFF_FFFF;
    if low == SCREEN_HDC {
        return Some((0, 0));
    }
    if (low & 0xFFFF_0000) == WINDOW_HDC_PREFIX {
        let slot = (low & 0xFFFF) as usize;
        if slot >= MAX_WINDOWS {
            return None;
        }
        let pid = ops.current_pid();
        return with_gui_table(|tbl| {
            let p_idx = ensure_proc_slot(tbl, pid);
            let win = &tbl.procs[p_idx].windows[slot];
            if win.in_use {
                Some(win.client_origin())
            } else {
                None
            }
        });
    }
    None
}

pub fn u32_get_dc(ops: &dyn SyscallHost, hwnd: u64) -> u64 {
    if hwnd == 0 {
        return SCREEN_HDC;
    }
    let pid = ops.current_pid();
    let res = with_gui_table(|tbl| {
        let p_idx = ensure_proc_slot(tbl, pid);
        for (slot, w) in tbl.procs[p_idx].windows.iter().enumerate() {
            if w.in_use && w.hwnd == hwnd {
                return Some(WINDOW_HDC_PREFIX | (slot as u64));
            }
        }
        None
    });
    match res {
        Some(hdc) => hdc,
        None => {
            set_last_error(ops, ERROR_INVALID_WINDOW_HANDLE);
            0
        }
    }
}

pub fn u32_register_class_ex_a(ops: &dyn SyscallHost, wcx_ptr: u64) -> u64 {
    if wcx_ptr == 0 {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let mut raw = [0u8; size_of::<WndClassExA64>()];
    if ops.copy_from_user(&mut raw, wcx_ptr).is_err() {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    // SAFETY: `raw` has exact size 80 (`WndClassExA64`) and `read_unaligned` avoids alignment UB.
    let wcx = unsafe { core::ptr::read_unaligned(raw.as_ptr() as *const WndClassExA64) };
    if wcx.cb_size != size_of::<WndClassExA64>() as u32
        || wcx.lpfn_wnd_proc == 0
        || wcx.lpsz_class_name == 0
    {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let mut cname = [0u8; 48];
    let Some(clen) = read_cstr(ops, wcx.lpsz_class_name, &mut cname) else {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    if clen == 0 {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let bg_rgb = decode_brush_rgb(wcx.hbr_background);
    let pid = ops.current_pid();
    let atom_opt = with_gui_table(|tbl| {
        let p_idx = ensure_proc_slot(tbl, pid);
        let proc = &mut tbl.procs[p_idx];
        for (i, slot) in proc.classes.iter_mut().enumerate() {
            if !slot.in_use
                || (slot.name_len == clen
                    && slot.name[..clen].eq_ignore_ascii_case(&cname[..clen]))
            {
                let atom = 0xC001u16 + (i as u16);
                slot.in_use = true;
                slot.atom = atom;
                slot.name = cname;
                slot.name_len = clen;
                slot.wnd_proc = wcx.lpfn_wnd_proc;
                slot.bg_rgb = bg_rgb;
                return Some(atom);
            }
        }
        None
    });
    match atom_opt {
        Some(a) => u64::from(a),
        None => {
            set_last_error(ops, ERROR_INVALID_PARAMETER);
            0
        }
    }
}

pub fn u32_create_window_ex_a(
    ops: &dyn SyscallHost,
    _ex_style: u64,
    class_ptr: u64,
    title_ptr: u64,
    style_raw: u64,
    user_rsp: u64,
) -> u64 {
    let (Ok(x_u64), Ok(y_u64), Ok(w_u64), Ok(h_u64)) = (
        read_stack_u64(ops, user_rsp, 0x28),
        read_stack_u64(ops, user_rsp, 0x30),
        read_stack_u64(ops, user_rsp, 0x38),
        read_stack_u64(ops, user_rsp, 0x40),
    ) else {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    if class_ptr == 0 {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }

    let mut cname = [0u8; 48];
    let (by_atom, clen) = if class_ptr < 0x1_0000 {
        (Some(class_ptr as u16), 0)
    } else {
        let Some(n) = read_cstr(ops, class_ptr, &mut cname) else {
            set_last_error(ops, ERROR_INVALID_PARAMETER);
            return 0;
        };
        (None, n)
    };

    let mut title = [0u8; 64];
    let tlen = read_cstr(ops, title_ptr, &mut title).unwrap_or(0);

    let mut x = x_u64 as i32;
    let mut y = y_u64 as i32;
    let mut w = w_u64 as i32;
    let mut h = h_u64 as i32;
    if x == CW_USEDEFAULT {
        x = 380;
    }
    if y == CW_USEDEFAULT {
        y = 90;
    }
    if w == CW_USEDEFAULT || w <= 0 {
        w = 240;
    }
    if h == CW_USEDEFAULT || h <= 0 {
        h = 180;
    }
    let visible = ((style_raw as u32) & WS_VISIBLE) != 0;
    let borderless = ((style_raw as u32) & WS_POPUP) != 0;
    let now = ops.monotonic_ms() as u32;
    let (mx, my, _) = ops.poll_pointer_state();
    let pid = ops.current_pid();

    let created = with_gui_table(|tbl| {
        let p_idx = ensure_proc_slot(tbl, pid);
        let proc = &mut tbl.procs[p_idx];
        let cls_opt = proc.classes.iter().find(|c| {
            c.in_use
                && match by_atom {
                    Some(a) => c.atom == a,
                    None => c.name_len == clen && c.name[..clen].eq_ignore_ascii_case(&cname[..clen]),
                }
        });
        let Some(cls) = cls_opt.copied() else {
            return Err(ERROR_CLASS_DOES_NOT_EXIST);
        };
        let Some(w_slot) = proc.windows.iter().position(|w| !w.in_use) else {
            return Err(ERROR_INVALID_PARAMETER);
        };
        let hwnd = HWND_PREFIX | ((w_slot as u64) + 1);
        let rec = WindowRecord {
            in_use: true,
            hwnd,
            wnd_proc: cls.wnd_proc,
            bg_rgb: cls.bg_rgb,
            title,
            title_len: tlen,
            x,
            y,
            w,
            h,
            visible,
            borderless,
            dirty_paint: visible,
            surface_id: 0,
        };
        let (cw, ch) = rec.client_size();
        proc.windows[w_slot] = rec;
        let _ = proc.enqueue(QueuedMsg {
            hwnd,
            message: WM_CREATE,
            w_param: 0,
            l_param: 0,
            time: now,
            pt_x: mx,
            pt_y: my,
        });
        let _ = proc.enqueue(QueuedMsg {
            hwnd,
            message: WM_SIZE,
            w_param: 0,
            l_param: make_lparam_xy(cw, ch),
            time: now,
            pt_x: mx,
            pt_y: my,
        });
        Ok(rec)
    });

    match created {
        Ok(rec) => {
            if rec.visible {
                if let Ok(sid) = ops.create_window_surface(
                    rec.x,
                    rec.y,
                    rec.w as u32,
                    rec.h as u32,
                    rec.bg_rgb,
                    &rec.title[..rec.title_len],
                ) {
                    with_gui_table(|tbl| {
                        let p_idx = ensure_proc_slot(tbl, pid);
                        if let Some(w) = tbl.procs[p_idx]
                            .windows
                            .iter_mut()
                            .find(|w| w.in_use && w.hwnd == rec.hwnd)
                        {
                            w.surface_id = sid;
                        }
                    });
                } else {
                    paint_window_chrome(ops, &rec);
                }
            }
            rec.hwnd
        }
        Err(err) => {
            set_last_error(ops, err);
            0
        }
    }
}

pub fn u32_show_window(ops: &dyn SyscallHost, hwnd: u64, cmd_show_raw: u64) -> u64 {
    let show = (cmd_show_raw as i32) != 0;
    let now = ops.monotonic_ms() as u32;
    let (mx, my, _) = ops.poll_pointer_state();
    let pid = ops.current_pid();
    let res = with_gui_table(|tbl| {
        let p_idx = ensure_proc_slot(tbl, pid);
        let proc = &mut tbl.procs[p_idx];
        let mut found_idx = None;
        for (i, w) in proc.windows.iter().enumerate() {
            if w.in_use && w.hwnd == hwnd {
                found_idx = Some(i);
                break;
            }
        }
        let i = found_idx?;
        let was_vis = proc.windows[i].visible;
        proc.windows[i].visible = show;
        if show {
            proc.windows[i].dirty_paint = true;
        }
        let copy = proc.windows[i];
        let _ = proc.enqueue(QueuedMsg {
            hwnd,
            message: WM_SHOWWINDOW,
            w_param: u64::from(show),
            l_param: 0,
            time: now,
            pt_x: mx,
            pt_y: my,
        });
        Some((was_vis, copy))
    });
    match res {
        Some((was_vis, win)) => {
            if win.visible {
                paint_window_chrome(ops, &win);
            }
            u64::from(was_vis)
        }
        None => {
            set_last_error(ops, ERROR_INVALID_WINDOW_HANDLE);
            0
        }
    }
}

pub fn u32_update_window(ops: &dyn SyscallHost, hwnd: u64) -> u64 {
    let now = ops.monotonic_ms() as u32;
    let (mx, my, _) = ops.poll_pointer_state();
    let pid = ops.current_pid();
    let ok = with_gui_table(|tbl| {
        let p_idx = ensure_proc_slot(tbl, pid);
        let proc = &mut tbl.procs[p_idx];
        let Some(w) = proc.windows.iter_mut().find(|w| w.in_use && w.hwnd == hwnd) else {
            return false;
        };
        if w.visible && w.dirty_paint {
            w.dirty_paint = false;
            let _ = proc.enqueue(QueuedMsg {
                hwnd,
                message: WM_PAINT,
                w_param: 0,
                l_param: 0,
                time: now,
                pt_x: mx,
                pt_y: my,
            });
        }
        true
    });
    if !ok {
        set_last_error(ops, ERROR_INVALID_WINDOW_HANDLE);
        return 0;
    }
    1
}

pub fn u32_destroy_window(ops: &dyn SyscallHost, hwnd: u64) -> u64 {
    let now = ops.monotonic_ms() as u32;
    let (mx, my, _) = ops.poll_pointer_state();
    let pid = ops.current_pid();
    let destroyed_sid = with_gui_table(|tbl| {
        let p_idx = ensure_proc_slot(tbl, pid);
        let proc = &mut tbl.procs[p_idx];
        let Some(w) = proc.windows.iter_mut().find(|w| w.in_use && w.hwnd == hwnd) else {
            return None;
        };
        let sid = w.surface_id;
        w.surface_id = 0;
        w.visible = false;
        w.dirty_paint = false;
        let _ = proc.enqueue(QueuedMsg {
            hwnd,
            message: WM_DESTROY,
            w_param: 0,
            l_param: 0,
            time: now,
            pt_x: mx,
            pt_y: my,
        });
        Some(sid)
    });
    match destroyed_sid {
        Some(sid) => {
            if sid != 0 {
                ops.destroy_window_surface(sid);
            }
            1
        }
        None => {
            set_last_error(ops, ERROR_INVALID_WINDOW_HANDLE);
            0
        }
    }
}

pub fn u32_get_wndproc(ops: &dyn SyscallHost, hwnd: u64) -> u64 {
    if hwnd == 0 {
        return 0;
    }
    let pid = ops.current_pid();
    with_gui_table(|tbl| {
        let p_idx = ensure_proc_slot(tbl, pid);
        tbl.procs[p_idx]
            .windows
            .iter()
            .find(|w| w.in_use && w.hwnd == hwnd)
            .map(|w| w.wnd_proc)
            .unwrap_or(0)
    })
}

fn pump_hardware_and_paint_events(ops: &dyn SyscallHost, proc: &mut ProcGuiState) {
    let (mx, my, btns) = ops.poll_pointer_state();
    let now = ops.monotonic_ms() as u32;

    if !proc.mouse_seeded {
        proc.last_mouse_x = mx;
        proc.last_mouse_y = my;
        proc.last_mouse_btns = btns;
        proc.mouse_seeded = true;
    } else if mx != proc.last_mouse_x || my != proc.last_mouse_y || btns != proc.last_mouse_btns {
        // Deliver pointer messages to topmost visible window containing `(mx, my)`, or first visible window.
        let target_opt = proc
            .windows
            .iter()
            .rev()
            .find(|w| {
                w.in_use
                    && w.visible
                    && mx >= w.x
                    && mx < w.x + w.w
                    && my >= w.y
                    && my < w.y + w.h
            })
            .or_else(|| proc.windows.iter().rev().find(|w| w.in_use && w.visible))
            .copied();

        if let Some(win) = target_opt {
            let (cx, cy) = win.client_origin();
            let lp = make_lparam_xy(mx - cx, my - cy);
            let wp = u64::from(btns & 0x07);
            if mx != proc.last_mouse_x || my != proc.last_mouse_y {
                let _ = proc.enqueue(QueuedMsg {
                    hwnd: win.hwnd,
                    message: WM_MOUSEMOVE,
                    w_param: wp,
                    l_param: lp,
                    time: now,
                    pt_x: mx,
                    pt_y: my,
                });
            }
            let diff = proc.last_mouse_btns ^ btns;
            if (diff & 1) != 0 {
                let m = if (btns & 1) != 0 {
                    WM_LBUTTONDOWN
                } else {
                    WM_LBUTTONUP
                };
                let _ = proc.enqueue(QueuedMsg {
                    hwnd: win.hwnd,
                    message: m,
                    w_param: wp,
                    l_param: lp,
                    time: now,
                    pt_x: mx,
                    pt_y: my,
                });
            }
            if (diff & 2) != 0 {
                let m = if (btns & 2) != 0 {
                    WM_RBUTTONDOWN
                } else {
                    WM_RBUTTONUP
                };
                let _ = proc.enqueue(QueuedMsg {
                    hwnd: win.hwnd,
                    message: m,
                    w_param: wp,
                    l_param: lp,
                    time: now,
                    pt_x: mx,
                    pt_y: my,
                });
            }
        }
        proc.last_mouse_x = mx;
        proc.last_mouse_y = my;
        proc.last_mouse_btns = btns;
    }

    // Pump non-blocking keyboard bytes from stdin (handle 0) as `WM_KEYDOWN`
    // when console is in raw mode (so `ESC` returns immediately without blocking).
    if ops.console_get_mode(0).map(|(raw, _)| raw).unwrap_or(false) {
        if let Ok((readable, _)) = ops.poll_handle(0) {
            if readable {
                let mut kbuf = [0u8; 4];
                if let Ok(n) = ops.read_handle(0, &mut kbuf) {
                    if let Some(win) = proc
                        .windows
                        .iter()
                        .rev()
                        .find(|w| w.in_use && w.visible)
                        .copied()
                    {
                        for &byte in &kbuf[..n] {
                            let _ = proc.enqueue(QueuedMsg {
                                hwnd: win.hwnd,
                                message: WM_KEYDOWN,
                                w_param: u64::from(byte),
                                l_param: 0,
                                time: now,
                                pt_x: mx,
                                pt_y: my,
                            });
                        }
                    }
                }
            }
        }
    }

    // Check compositor close-button requests and translate into Win32 WM_CLOSE.
    let mut close_hwnds = [0u64; MAX_WINDOWS];
    let mut close_n = 0usize;
    for w in proc.windows.iter() {
        if w.in_use && w.surface_id != 0 && ops.take_surface_close_request(w.surface_id) {
            close_hwnds[close_n] = w.hwnd;
            close_n += 1;
        }
    }
    for &hwnd in &close_hwnds[..close_n] {
        let _ = proc.enqueue(QueuedMsg {
            hwnd,
            message: WM_CLOSE,
            w_param: 0,
            l_param: 0,
            time: now,
            pt_x: mx,
            pt_y: my,
        });
    }

    // Standard Win32 low-priority `WM_PAINT`: synthesized when queue is empty and a window is dirty.
    if proc.q_len == 0 {
        if let Some(win) = proc
            .windows
            .iter()
            .find(|w| w.in_use && w.visible && w.dirty_paint)
            .copied()
        {
            let _ = proc.enqueue(QueuedMsg {
                hwnd: win.hwnd,
                message: WM_PAINT,
                w_param: 0,
                l_param: 0,
                time: now,
                pt_x: mx,
                pt_y: my,
            });
        }
    }
}

fn write_msg_to_user(ops: &dyn SyscallHost, dst_ptr: u64, qm: QueuedMsg) -> bool {
    let out = WinMsg64 {
        hwnd: qm.hwnd,
        message: qm.message,
        _pad0: 0,
        w_param: qm.w_param,
        l_param: qm.l_param,
        time: qm.time,
        pt: WinPoint {
            x: qm.pt_x,
            y: qm.pt_y,
        },
        _pad1: 0,
    };
    // SAFETY: `WinMsg64` is `#[repr(C)]` (48 bytes) with all padding fields explicitly zeroed.
    let bytes = unsafe {
        core::slice::from_raw_parts(
            (&out as *const WinMsg64) as *const u8,
            size_of::<WinMsg64>(),
        )
    };
    ops.copy_to_user(dst_ptr, bytes).is_ok()
}

pub fn u32_peek_message_a(
    ops: &dyn SyscallHost,
    msg_ptr: u64,
    hwnd_filter: u64,
    min_raw: u64,
    max_raw: u64,
    user_rsp: u64,
) -> u64 {
    if msg_ptr == 0 {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let Ok(remove_flags) = read_stack_u64(ops, user_rsp, 0x28) else {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    };
    let remove = ((remove_flags as u32) & PM_REMOVE) != 0;
    let pid = ops.current_pid();
    let found = with_gui_table(|tbl| {
        let p_idx = ensure_proc_slot(tbl, pid);
        let proc = &mut tbl.procs[p_idx];
        pump_hardware_and_paint_events(ops, proc);
        proc.peek(hwnd_filter, min_raw as u32, max_raw as u32, remove)
    });
    let Some(qm) = found else {
        return 0;
    };
    if !write_msg_to_user(ops, msg_ptr, qm) {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    1
}

pub fn u32_get_message_a(
    ops: &dyn SyscallHost,
    msg_ptr: u64,
    hwnd_filter: u64,
    min_raw: u64,
    max_raw: u64,
) -> u64 {
    if msg_ptr == 0 {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return u64::MAX; // (BOOL)-1
    }
    let pid = ops.current_pid();
    loop {
        let found = with_gui_table(|tbl| {
            let p_idx = ensure_proc_slot(tbl, pid);
            let proc = &mut tbl.procs[p_idx];
            pump_hardware_and_paint_events(ops, proc);
            proc.peek(hwnd_filter, min_raw as u32, max_raw as u32, true)
        });
        if let Some(qm) = found {
            if !write_msg_to_user(ops, msg_ptr, qm) {
                set_last_error(ops, ERROR_INVALID_PARAMETER);
                return u64::MAX;
            }
            return if qm.message == WM_QUIT { 0 } else { 1 };
        }
        ops.sleep_ns(5_000_000);
    }
}

pub fn u32_translate_message(ops: &dyn SyscallHost, msg_ptr: u64) -> u64 {
    if msg_ptr == 0 {
        return 0;
    }
    let mut raw = [0u8; size_of::<WinMsg64>()];
    if ops.copy_from_user(&mut raw, msg_ptr).is_err() {
        return 0;
    }
    // SAFETY: `raw` is 48 bytes (`WinMsg64`) read via `read_unaligned`.
    let m = unsafe { core::ptr::read_unaligned(raw.as_ptr() as *const WinMsg64) };
    if m.message == WM_KEYDOWN && (0x20..=0x7E).contains(&m.w_param) {
        let pid = ops.current_pid();
        with_gui_table(|tbl| {
            let p_idx = ensure_proc_slot(tbl, pid);
            let _ = tbl.procs[p_idx].enqueue(QueuedMsg {
                hwnd: m.hwnd,
                message: WM_CHAR,
                w_param: m.w_param,
                l_param: m.l_param,
                time: m.time,
                pt_x: m.pt.x,
                pt_y: m.pt.y,
            });
        });
        return 1;
    }
    0
}

pub fn u32_post_message_a(
    ops: &dyn SyscallHost,
    hwnd: u64,
    message_raw: u64,
    w_param: u64,
    l_param: u64,
) -> u64 {
    let now = ops.monotonic_ms() as u32;
    let (mx, my, _) = ops.poll_pointer_state();
    let pid = ops.current_pid();
    let ok = with_gui_table(|tbl| {
        let p_idx = ensure_proc_slot(tbl, pid);
        let proc = &mut tbl.procs[p_idx];
        if hwnd != 0 && !proc.windows.iter().any(|w| w.in_use && w.hwnd == hwnd) {
            return false;
        }
        proc.enqueue(QueuedMsg {
            hwnd,
            message: message_raw as u32,
            w_param,
            l_param,
            time: now,
            pt_x: mx,
            pt_y: my,
        })
    });
    if !ok {
        set_last_error(ops, ERROR_INVALID_WINDOW_HANDLE);
        return 0;
    }
    1
}

pub fn u32_post_quit_message(ops: &dyn SyscallHost, exit_code_raw: u64) -> u64 {
    let now = ops.monotonic_ms() as u32;
    let (mx, my, _) = ops.poll_pointer_state();
    let pid = ops.current_pid();
    with_gui_table(|tbl| {
        let p_idx = ensure_proc_slot(tbl, pid);
        let _ = tbl.procs[p_idx].enqueue(QueuedMsg {
            hwnd: 0,
            message: WM_QUIT,
            w_param: exit_code_raw,
            l_param: 0,
            time: now,
            pt_x: mx,
            pt_y: my,
        });
    });
    0
}

pub fn u32_def_window_proc_a(
    ops: &dyn SyscallHost,
    hwnd: u64,
    message_raw: u64,
    _w_param: u64,
    _l_param: u64,
) -> u64 {
    let msg = message_raw as u32;
    if msg == WM_CLOSE {
        let _ = u32_destroy_window(ops, hwnd);
    } else if msg == WM_PAINT {
        let pid = ops.current_pid();
        with_gui_table(|tbl| {
            let p_idx = ensure_proc_slot(tbl, pid);
            if let Some(w) = tbl.procs[p_idx]
                .windows
                .iter_mut()
                .find(|w| w.in_use && w.hwnd == hwnd)
            {
                w.dirty_paint = false;
            }
        });
    }
    0
}

pub fn u32_begin_paint(ops: &dyn SyscallHost, hwnd: u64, ps_ptr: u64) -> u64 {
    if ps_ptr == 0 {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let pid = ops.current_pid();
    let info = with_gui_table(|tbl| {
        let p_idx = ensure_proc_slot(tbl, pid);
        for (slot, w) in tbl.procs[p_idx].windows.iter_mut().enumerate() {
            if w.in_use && w.hwnd == hwnd {
                w.dirty_paint = false;
                return Some((slot, *w));
            }
        }
        None
    });
    let Some((slot, win)) = info else {
        set_last_error(ops, ERROR_INVALID_WINDOW_HANDLE);
        return 0;
    };
    if win.visible && !win.borderless {
        let (cx, cy) = win.client_origin();
        let (cw, ch) = win.client_size();
        let _ = ops.draw_rect(
            cx.max(0) as u32,
            cy.max(0) as u32,
            cw as u32,
            ch as u32,
            win.bg_rgb,
        );
    }
    let (cw, ch) = win.client_size();
    let hdc = WINDOW_HDC_PREFIX | (slot as u64);
    let ps = PaintStruct64 {
        hdc,
        f_erase: 1,
        rc_paint: WinRect {
            left: 0,
            top: 0,
            right: cw,
            bottom: ch,
        },
        f_restore: 0,
        f_inc_update: 0,
        rgb_reserved: [0; 32],
        _pad: 0,
    };
    // SAFETY: `PaintStruct64` is `#[repr(C)]` (72 bytes) with all padding fields initialized.
    let bytes = unsafe {
        core::slice::from_raw_parts(
            (&ps as *const PaintStruct64) as *const u8,
            size_of::<PaintStruct64>(),
        )
    };
    if ops.copy_to_user(ps_ptr, bytes).is_err() {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    hdc
}

pub fn u32_end_paint(ops: &dyn SyscallHost, hwnd: u64, ps_ptr: u64) -> u64 {
    if hwnd == 0 || ps_ptr == 0 {
        return 0;
    }
    let _ = ops;
    1
}

pub fn u32_invalidate_rect(ops: &dyn SyscallHost, hwnd: u64, _rect_ptr: u64, _erase: u64) -> u64 {
    let pid = ops.current_pid();
    let ok = with_gui_table(|tbl| {
        let p_idx = ensure_proc_slot(tbl, pid);
        let Some(w) = tbl.procs[p_idx]
            .windows
            .iter_mut()
            .find(|w| w.in_use && w.hwnd == hwnd)
        else {
            return false;
        };
        w.dirty_paint = true;
        true
    });
    if !ok {
        set_last_error(ops, ERROR_INVALID_WINDOW_HANDLE);
        return 0;
    }
    1
}

pub fn u32_get_client_rect(ops: &dyn SyscallHost, hwnd: u64, rect_ptr: u64) -> u64 {
    if rect_ptr == 0 {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let pid = ops.current_pid();
    let sz_opt = with_gui_table(|tbl| {
        let p_idx = ensure_proc_slot(tbl, pid);
        tbl.procs[p_idx]
            .windows
            .iter()
            .find(|w| w.in_use && w.hwnd == hwnd)
            .map(|w| w.client_size())
    });
    let Some((cw, ch)) = sz_opt else {
        set_last_error(ops, ERROR_INVALID_WINDOW_HANDLE);
        return 0;
    };
    let rc = WinRect {
        left: 0,
        top: 0,
        right: cw,
        bottom: ch,
    };
    // SAFETY: `WinRect` is `#[repr(C)]` (16 bytes) with no padding.
    let bytes = unsafe {
        core::slice::from_raw_parts((&rc as *const WinRect) as *const u8, size_of::<WinRect>())
    };
    if ops.copy_to_user(rect_ptr, bytes).is_err() {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    1
}

pub fn u32_get_cursor_pos(ops: &dyn SyscallHost, pt_ptr: u64) -> u64 {
    if pt_ptr == 0 {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    let (x, y, _) = ops.poll_pointer_state();
    let pt = WinPoint { x, y };
    // SAFETY: `WinPoint` is `#[repr(C)]` (8 bytes) with no padding.
    let bytes = unsafe {
        core::slice::from_raw_parts((&pt as *const WinPoint) as *const u8, size_of::<WinPoint>())
    };
    if ops.copy_to_user(pt_ptr, bytes).is_err() {
        set_last_error(ops, ERROR_INVALID_PARAMETER);
        return 0;
    }
    1
}

#[inline]
fn read_stack_u64(ops: &dyn SyscallHost, user_rsp: u64, off: u64) -> Result<u64, ()> {
    let mut raw = [0u8; 8];
    ops.copy_from_user(&mut raw, user_rsp.wrapping_add(off))
        .map_err(|_| ())?;
    Ok(u64::from_le_bytes(raw))
}

// ---------------------------------------------------------------------------
// Extended GDI 2D primitives & DrawTextA (see docs/specs/win32-gdi2d-and-wayland-bridge.md)
// ---------------------------------------------------------------------------

pub const MEM_HDC_PREFIX: u64 = 0x0004_0000;
const BRUSH_TAG: u64 = 0x8000_0000;
const PEN_TAG: u64 = 0x8100_0000;
const NULL_PEN_HANDLE: u64 = 0x8200_0000;
const NULL_BRUSH_HANDLE: u64 = 0x8200_0001;
const DIB_TAG: u64 = 0x8400_0000;

const PS_NULL: u32 = 5;
const DT_CENTER: u32 = 0x1;
const DT_VCENTER: u32 = 0x4;

const MAX_GDI_DCS: usize = 16;
const MAX_DIBS: usize = 8;

#[repr(C)]
#[derive(Clone, Copy)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

const _: () = assert!(size_of::<BitmapInfoHeader>() == 40);
const _: () = assert!(offset_of!(BitmapInfoHeader, bi_width) == 4);
const _: () = assert!(offset_of!(BitmapInfoHeader, bi_height) == 8);
const _: () = assert!(offset_of!(BitmapInfoHeader, bi_bit_count) == 14);
const _: () = assert!(offset_of!(BitmapInfoHeader, bi_compression) == 16);

#[derive(Clone, Copy)]
struct DcState {
    in_use: bool,
    pid: u64,
    hdc: u64,
    brush: u64,
    pen: u64,
    bitmap: u64,
    cur_x: i32,
    cur_y: i32,
}

impl DcState {
    const fn empty() -> Self {
        Self {
            in_use: false,
            pid: 0,
            hdc: 0,
            brush: BRUSH_TAG | 0x00FF_FFFF, // WHITE_BRUSH
            pen: PEN_TAG,                   // BLACK_PEN
            bitmap: 0,
            cur_x: 0,
            cur_y: 0,
        }
    }
}

#[derive(Clone, Copy)]
struct DibSlot {
    in_use: bool,
    pid: u64,
    width: u32,
    height: u32,
    top_down: bool,
    bits_ptr: u64,
    byte_len: usize,
}

impl DibSlot {
    const fn empty() -> Self {
        Self {
            in_use: false,
            pid: 0,
            width: 0,
            height: 0,
            top_down: false,
            bits_ptr: 0,
            byte_len: 0,
        }
    }
}

struct GdiExtState {
    dcs: [DcState; MAX_GDI_DCS],
    dibs: [DibSlot; MAX_DIBS],
}

impl GdiExtState {
    const fn new() -> Self {
        Self {
            dcs: [DcState::empty(); MAX_GDI_DCS],
            dibs: [DibSlot::empty(); MAX_DIBS],
        }
    }
}

static GDI_EXT_LOCK: AtomicBool = AtomicBool::new(false);
static mut GDI_EXT: GdiExtState = GdiExtState::new();

fn with_gdi_ext<R>(f: impl FnOnce(&mut GdiExtState) -> R) -> R {
    while GDI_EXT_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        spin_loop();
    }
    // SAFETY: Protected by `GDI_EXT_LOCK` spinlock.
    let res = unsafe { f(&mut *core::ptr::addr_of_mut!(GDI_EXT)) };
    GDI_EXT_LOCK.store(false, Ordering::Release);
    res
}

#[inline]
fn colorref_to_rgb(colorref: u32) -> u32 {
    let r = colorref & 0xFF;
    let g = (colorref >> 8) & 0xFF;
    let b = (colorref >> 16) & 0xFF;
    (r << 16) | (g << 8) | b
}

fn ensure_dc_slot(st: &mut GdiExtState, pid: u64, hdc: u64) -> Option<usize> {
    if let Some(i) = st.dcs.iter().position(|d| d.in_use && d.pid == pid && d.hdc == hdc) {
        return Some(i);
    }
    if (hdc & !0xFF) == WINDOW_HDC_PREFIX || hdc == SCREEN_HDC {
        if let Some(i) = st.dcs.iter().position(|d| !d.in_use) {
            st.dcs[i] = DcState::empty();
            st.dcs[i].in_use = true;
            st.dcs[i].pid = pid;
            st.dcs[i].hdc = hdc;
            return Some(i);
        }
    }
    None
}

fn dib_for_hdc(st: &GdiExtState, pid: u64, hdc: u64) -> Option<DibSlot> {
    let dc = st.dcs.iter().find(|d| d.in_use && d.pid == pid && d.hdc == hdc)?;
    if (dc.bitmap & 0xFFFF_0000) != DIB_TAG {
        return None;
    }
    let slot = (dc.bitmap & 0xFFFF) as usize;
    let dib = st.dibs.get(slot)?;
    if dib.in_use && dib.pid == pid {
        Some(*dib)
    } else {
        None
    }
}

fn dib_set_pixel(ops: &dyn SyscallHost, dib: DibSlot, x: i32, y: i32, rgb: u32) {
    if x < 0 || y < 0 || x >= dib.width as i32 || y >= dib.height as i32 {
        return;
    }
    let row = if dib.top_down {
        y as usize
    } else {
        (dib.height as usize).saturating_sub(1 + y as usize)
    };
    let off = (row * (dib.width as usize) + (x as usize)) * 4;
    if off + 4 <= dib.byte_len {
        let _ = ops.copy_to_user(dib.bits_ptr.wrapping_add(off as u64), &rgb.to_le_bytes());
    }
}

pub fn gdi_create_pen(style: u64, _width: u64, color: u64) -> u64 {
    if (style as u32) == PS_NULL {
        NULL_PEN_HANDLE
    } else {
        PEN_TAG | u64::from(colorref_to_rgb(color as u32))
    }
}

pub fn gdi_get_stock_object(index: u64) -> u64 {
    match index as u32 {
        0 => BRUSH_TAG | 0x00FF_FFFF, // WHITE_BRUSH
        1 => BRUSH_TAG | 0x00C0_C0C0, // LTGRAY_BRUSH
        2 => BRUSH_TAG | 0x0080_8080, // GRAY_BRUSH
        3 => BRUSH_TAG | 0x0040_4040, // DKGRAY_BRUSH
        4 => BRUSH_TAG | 0x0000_0000, // BLACK_BRUSH
        5 => NULL_BRUSH_HANDLE,       // NULL_BRUSH
        6 => PEN_TAG | 0x00FF_FFFF,   // WHITE_PEN
        7 => PEN_TAG | 0x0000_0000,   // BLACK_PEN
        8 => NULL_PEN_HANDLE,         // NULL_PEN
        _ => 0,
    }
}

pub fn gdi_select_object(ops: &dyn SyscallHost, hdc: u64, hobj: u64) -> u64 {
    let pid = ops.current_pid();
    with_gdi_ext(|st| {
        let Some(idx) = ensure_dc_slot(st, pid, hdc) else {
            return 0;
        };
        let dc = &mut st.dcs[idx];
        let tag = hobj & 0xFF00_0000;
        if tag == BRUSH_TAG || hobj == NULL_BRUSH_HANDLE {
            let prev = dc.brush;
            dc.brush = hobj;
            prev
        } else if tag == PEN_TAG || hobj == NULL_PEN_HANDLE {
            let prev = dc.pen;
            dc.pen = hobj;
            prev
        } else if tag == DIB_TAG {
            let prev = dc.bitmap;
            dc.bitmap = hobj;
            prev
        } else {
            0
        }
    })
}

pub fn gdi_move_to_ex(ops: &dyn SyscallHost, hdc: u64, x: u64, y: u64, prev_pt_ptr: u64) -> u64 {
    let pid = ops.current_pid();
    let prev = with_gdi_ext(|st| {
        let idx = ensure_dc_slot(st, pid, hdc)?;
        let dc = &mut st.dcs[idx];
        let old = (dc.cur_x, dc.cur_y);
        dc.cur_x = x as i32;
        dc.cur_y = y as i32;
        Some(old)
    });
    let Some((ox, oy)) = prev else {
        return 0;
    };
    if prev_pt_ptr != 0 {
        let pt = WinPoint { x: ox, y: oy };
        // SAFETY: `WinPoint` is `#[repr(C)]` (8 bytes) with no padding.
        let bytes = unsafe {
            core::slice::from_raw_parts((&pt as *const WinPoint) as *const u8, size_of::<WinPoint>())
        };
        let _ = ops.copy_to_user(prev_pt_ptr, bytes);
    }
    1
}

pub fn gdi_line_to(ops: &dyn SyscallHost, hdc: u64, x: u64, y: u64) -> u64 {
    let pid = ops.current_pid();
    let x1 = x as i32;
    let y1 = y as i32;
    let info = with_gdi_ext(|st| {
        let idx = ensure_dc_slot(st, pid, hdc)?;
        let (x0, y0, pen) = (st.dcs[idx].cur_x, st.dcs[idx].cur_y, st.dcs[idx].pen);
        let dib = dib_for_hdc(st, pid, hdc);
        st.dcs[idx].cur_x = x1;
        st.dcs[idx].cur_y = y1;
        Some((x0, y0, pen, dib))
    });
    let Some((x0, y0, pen, dib_opt)) = info else {
        return 0;
    };
    if pen == NULL_PEN_HANDLE {
        return 1;
    }
    let rgb = (pen & 0x00FF_FFFF) as u32;
    if let Some(dib) = dib_opt {
        let mut cx = x0;
        let mut cy = y0;
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        for _ in 0..4096 {
            dib_set_pixel(ops, dib, cx, cy, rgb);
            if cx == x1 && cy == y1 {
                break;
            }
            let e2 = err * 2;
            if e2 >= dy {
                err += dy;
                cx += sx;
            }
            if e2 <= dx {
                err += dx;
                cy += sy;
            }
        }
        return 1;
    }
    if let Some(sid) = resolve_hdc_surface_id(ops, hdc) {
        let _ = ops.surface_draw_line(sid, x0, y0, x1, y1, rgb);
        return 1;
    }
    0
}

pub fn gdi_rectangle(
    ops: &dyn SyscallHost,
    hdc: u64,
    left: u64,
    top: u64,
    right: u64,
    user_rsp: u64,
) -> u64 {
    let Ok(bottom_raw) = read_stack_u64(ops, user_rsp, 0x28) else {
        return 0;
    };
    let l = left as i32;
    let t = top as i32;
    let r = right as i32;
    let b = bottom_raw as i32;
    if r <= l || b <= t {
        return 0;
    }
    let pid = ops.current_pid();
    let (brush, pen, dib_opt) = with_gdi_ext(|st| {
        let Some(idx) = ensure_dc_slot(st, pid, hdc) else {
            return (NULL_BRUSH_HANDLE, NULL_PEN_HANDLE, None);
        };
        (
            st.dcs[idx].brush,
            st.dcs[idx].pen,
            dib_for_hdc(st, pid, hdc),
        )
    });
    if let Some(dib) = dib_opt {
        if brush != NULL_BRUSH_HANDLE {
            let fill = (brush & 0x00FF_FFFF) as u32;
            for py in t..b {
                for px in l..r {
                    dib_set_pixel(ops, dib, px, py, fill);
                }
            }
        }
        if pen != NULL_PEN_HANDLE {
            let edge = (pen & 0x00FF_FFFF) as u32;
            for px in l..r {
                dib_set_pixel(ops, dib, px, t, edge);
                dib_set_pixel(ops, dib, px, b - 1, edge);
            }
            for py in t..b {
                dib_set_pixel(ops, dib, l, py, edge);
                dib_set_pixel(ops, dib, r - 1, py, edge);
            }
        }
        return 1;
    }
    if let Some(sid) = resolve_hdc_surface_id(ops, hdc) {
        if brush != NULL_BRUSH_HANDLE {
            let fill = (brush & 0x00FF_FFFF) as u32;
            let _ = ops.surface_fill_rect(sid, l, t, r - l, b - t, fill);
        }
        if pen != NULL_PEN_HANDLE {
            let edge = (pen & 0x00FF_FFFF) as u32;
            let _ = ops.surface_draw_line(sid, l, t, r - 1, t, edge);
            let _ = ops.surface_draw_line(sid, l, b - 1, r - 1, b - 1, edge);
            let _ = ops.surface_draw_line(sid, l, t, l, b - 1, edge);
            let _ = ops.surface_draw_line(sid, r - 1, t, r - 1, b - 1, edge);
        }
        return 1;
    }
    0
}

pub fn gdi_set_pixel(ops: &dyn SyscallHost, hdc: u64, x: u64, y: u64, color: u64) -> u64 {
    let px = x as i32;
    let py = y as i32;
    let rgb = colorref_to_rgb(color as u32);
    let pid = ops.current_pid();
    let dib_opt = with_gdi_ext(|st| dib_for_hdc(st, pid, hdc));
    if let Some(dib) = dib_opt {
        dib_set_pixel(ops, dib, px, py, rgb);
        return color & 0x00FF_FFFF;
    }
    if let Some(sid) = resolve_hdc_surface_id(ops, hdc) {
        let _ = ops.surface_put_pixel(sid, px, py, rgb);
        return color & 0x00FF_FFFF;
    }
    u64::from(u32::MAX)
}

pub fn gdi_create_compatible_dc(ops: &dyn SyscallHost, _hdc: u64) -> u64 {
    let pid = ops.current_pid();
    with_gdi_ext(|st| {
        let Some(slot) = st.dcs.iter().position(|d| !d.in_use) else {
            return 0;
        };
        let hdc = MEM_HDC_PREFIX | (slot as u64 + 1);
        st.dcs[slot] = DcState::empty();
        st.dcs[slot].in_use = true;
        st.dcs[slot].pid = pid;
        st.dcs[slot].hdc = hdc;
        hdc
    })
}

pub fn gdi_delete_dc(ops: &dyn SyscallHost, hdc: u64) -> u64 {
    let pid = ops.current_pid();
    with_gdi_ext(|st| {
        if let Some(d) = st
            .dcs
            .iter_mut()
            .find(|d| d.in_use && d.pid == pid && d.hdc == hdc)
        {
            *d = DcState::empty();
            return 1;
        }
        0
    })
}

pub fn gdi_create_dib_section(
    ops: &dyn SyscallHost,
    _hdc: u64,
    bmi_ptr: u64,
    _usage: u64,
    ppv_bits_ptr: u64,
) -> u64 {
    if bmi_ptr == 0 || ppv_bits_ptr == 0 {
        return 0;
    }
    let mut hdr = [0u8; size_of::<BitmapInfoHeader>()];
    if ops.copy_from_user(&mut hdr, bmi_ptr).is_err() {
        return 0;
    }
    let width = i32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]);
    let height_raw = i32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]);
    let bit_count = u16::from_le_bytes([hdr[14], hdr[15]]);
    let top_down = height_raw < 0;
    let height = height_raw.unsigned_abs();
    if width <= 0 || width > 2048 || height == 0 || height > 2048 || bit_count != 32 {
        return 0;
    }
    let byte_len = (width as usize) * (height as usize) * 4;
    let aligned_len = (byte_len + 4095) & !4095;
    let Ok(bits_va) = ops.reserve_memory(
        None,
        aligned_len,
        crate::MapPerms {
            read: true,
            write: true,
            exec: false,
        },
    ) else {
        return 0;
    };
    if ops.commit_memory(bits_va, aligned_len).is_err() {
        let _ = ops.free_memory(bits_va, aligned_len);
        return 0;
    }
    let pid = ops.current_pid();
    let Some(slot) = with_gdi_ext(|st| {
        let s = st.dibs.iter().position(|d| !d.in_use)?;
        st.dibs[s] = DibSlot {
            in_use: true,
            pid,
            width: width as u32,
            height,
            top_down,
            bits_ptr: bits_va,
            byte_len,
        };
        Some(s)
    }) else {
        let _ = ops.free_memory(bits_va, aligned_len);
        return 0;
    };
    let _ = ops.copy_to_user(ppv_bits_ptr, &bits_va.to_le_bytes());
    DIB_TAG | (slot as u64)
}

pub fn gdi_bit_blt(
    ops: &dyn SyscallHost,
    dst_hdc: u64,
    dst_x: u64,
    dst_y: u64,
    cx: u64,
    user_rsp: u64,
) -> u64 {
    let Ok(cy_raw) = read_stack_u64(ops, user_rsp, 0x28) else {
        return 0;
    };
    let Ok(src_hdc) = read_stack_u64(ops, user_rsp, 0x30) else {
        return 0;
    };
    let Ok(src_x_raw) = read_stack_u64(ops, user_rsp, 0x38) else {
        return 0;
    };
    let Ok(src_y_raw) = read_stack_u64(ops, user_rsp, 0x40) else {
        return 0;
    };
    let w = cx as i32;
    let h = cy_raw as i32;
    if w <= 0 || h <= 0 || w > 1280 || h > 1024 {
        return 0;
    }
    let dx = dst_x as i32;
    let dy = dst_y as i32;
    let sx = src_x_raw as i32;
    let sy = src_y_raw as i32;
    let pid = ops.current_pid();
    let (src_dib_opt, dst_dib_opt) = with_gdi_ext(|st| {
        (dib_for_hdc(st, pid, src_hdc), dib_for_hdc(st, pid, dst_hdc))
    });
    let Some(src_dib) = src_dib_opt else {
        return 0;
    };
    let dst_sid = resolve_hdc_surface_id(ops, dst_hdc);
    let dst_origin = resolve_hdc_origin(ops, dst_hdc);
    if dst_sid.is_none() && dst_origin.is_none() {
        if let Some(dst_dib) = dst_dib_opt {
            let mut px = [0u8; 4];
            for r in 0..h {
                let srow = sy + r;
                if srow < 0 || srow >= src_dib.height as i32 {
                    continue;
                }
                let src_row_idx = if src_dib.top_down {
                    srow as usize
                } else {
                    (src_dib.height as usize).saturating_sub(1 + srow as usize)
                };
                for c in 0..w {
                    let scol = sx + c;
                    if scol < 0 || scol >= src_dib.width as i32 {
                        continue;
                    }
                    let off = (src_row_idx * (src_dib.width as usize) + (scol as usize)) * 4;
                    if ops
                        .copy_from_user(&mut px, src_dib.bits_ptr.wrapping_add(off as u64))
                        .is_ok()
                    {
                        dib_set_pixel(ops, dst_dib, dx + c, dy + r, u32::from_le_bytes(px));
                    }
                }
            }
            return 1;
        }
        return 0;
    }

    // Fast path: blit row-by-row from 32-bit DIB into framebuffer / compositor surface
    // using a bounded stack buffer (`#![no_std]`) and flush once at the end.
    // Borderless (`WS_POPUP`) full-screen desktops write directly to the backing
    // framebuffer and flush once to avoid triggering `composite_all()` on every row.
    let dst_is_borderless = is_hdc_borderless(ops, dst_hdc);
    let mut row_px = [0u32; 640];
    let mut row_bytes = [0u8; 640 * 4];
    let uw = (w as usize).min(row_px.len());
    let (ox, oy) = dst_origin.unwrap_or((0, 0));
    let mut flushed_fb = false;
    for r in 0..h {
        let srow = sy + r;
        if srow < 0 || srow >= src_dib.height as i32 {
            continue;
        }
        let src_row_idx = if src_dib.top_down {
            srow as usize
        } else {
            (src_dib.height as usize).saturating_sub(1 + srow as usize)
        };
        let sx_clamped = sx.max(0) as usize;
        let max_cols = (src_dib.width as usize).saturating_sub(sx_clamped).min(uw);
        if max_cols == 0 {
            continue;
        }
        let off = (src_row_idx * (src_dib.width as usize) + sx_clamped) * 4;
        let nbytes = max_cols * 4;
        if ops
            .copy_from_user(&mut row_bytes[..nbytes], src_dib.bits_ptr.wrapping_add(off as u64))
            .is_err()
        {
            continue;
        }
        for c in 0..max_cols {
            row_px[c] = u32::from_le_bytes([
                row_bytes[c * 4],
                row_bytes[c * 4 + 1],
                row_bytes[c * 4 + 2],
                row_bytes[c * 4 + 3],
            ]);
        }
        if !dst_is_borderless {
            if let Some(sid) = dst_sid {
                let _ =
                    ops.surface_blit_rect(sid, dx, dy + r, max_cols as u32, 1, &row_px[..max_cols]);
            }
        }
        let fx = ox + dx;
        let fy = oy + dy + r;
        if fx >= 0 && fy >= 0 {
            if ops
                .fb_blit_rect(fx as u32, fy as u32, max_cols as u32, 1, &row_px[..max_cols])
                .is_ok()
            {
                flushed_fb = true;
            }
        }
    }
    if flushed_fb {
        let fy0 = (oy + dy).max(0) as u32;
        ops.fb_flush_lines(fy0, h as u32);
    }
    1
}

pub fn u32_draw_text_a(
    ops: &dyn SyscallHost,
    hdc: u64,
    text_ptr: u64,
    count_raw: u64,
    rect_ptr: u64,
    user_rsp: u64,
) -> u64 {
    if text_ptr == 0 || rect_ptr == 0 {
        return 0;
    }
    let format = read_stack_u64(ops, user_rsp, 0x28).unwrap_or(0) as u32;
    let mut rc_raw = [0u8; 16];
    if ops.copy_from_user(&mut rc_raw, rect_ptr).is_err() {
        return 0;
    }
    let left = i32::from_le_bytes([rc_raw[0], rc_raw[1], rc_raw[2], rc_raw[3]]);
    let top = i32::from_le_bytes([rc_raw[4], rc_raw[5], rc_raw[6], rc_raw[7]]);
    let right = i32::from_le_bytes([rc_raw[8], rc_raw[9], rc_raw[10], rc_raw[11]]);
    let bottom = i32::from_le_bytes([rc_raw[12], rc_raw[13], rc_raw[14], rc_raw[15]]);

    let mut buf = [0u8; 128];
    let mut len = 0usize;
    let max_len = if (count_raw as i32) < 0 {
        buf.len()
    } else {
        (count_raw as usize).min(buf.len())
    };
    while len < max_len {
        let mut b = [0u8; 1];
        if ops.copy_from_user(&mut b, text_ptr.wrapping_add(len as u64)).is_err() {
            break;
        }
        if (count_raw as i32) < 0 && b[0] == 0 {
            break;
        }
        buf[len] = b[0];
        len += 1;
    }
    let text_w = (len as i32) * 8;
    let x = if (format & DT_CENTER) != 0 && right > left + text_w {
        left + (right - left - text_w) / 2
    } else {
        left
    };
    let y = if (format & DT_VCENTER) != 0 && bottom > top + 8 {
        top + (bottom - top - 8) / 2
    } else {
        top
    };
    if let Some(sid) = resolve_hdc_surface_id(ops, hdc) {
        let _ = ops.surface_draw_text(sid, x, y, &buf[..len], 0x001E_293B, None);
    } else {
        let _ = ops.draw_text(x.max(0) as u32, y.max(0) as u32, &buf[..len], 0x001E_293B, None);
    }
    8
}

#[cfg(test)]
mod gdi2d_tests {
    use super::*;

    #[test]
    fn colorref_swaps_red_and_blue() {
        assert_eq!(colorref_to_rgb(0x0033_2211), 0x0011_2233);
    }

    #[test]
    fn pen_and_stock_object_tags_are_distinct() {
        let white_brush = gdi_get_stock_object(0);
        let null_brush = gdi_get_stock_object(5);
        let null_pen = gdi_create_pen(PS_NULL as u64, 1, 0);
        let red_pen = gdi_create_pen(0, 1, 0x0000_00FF);
        assert_eq!(white_brush, BRUSH_TAG | 0x00FF_FFFF);
        assert_eq!(null_brush, NULL_BRUSH_HANDLE);
        assert_eq!(null_pen, NULL_PEN_HANDLE);
        assert_eq!(red_pen, PEN_TAG | 0x00FF_0000);
    }

    #[test]
    fn borderless_popup_uses_full_window_rect() {
        let mut w = WindowRecord::empty();
        w.x = 10;
        w.y = 20;
        w.w = 640;
        w.h = 360;
        w.borderless = false;
        assert_eq!(w.client_origin(), (10 + BORDER_W, 20 + TITLE_BAR_H + BORDER_W));
        assert_eq!(w.client_size(), (640 - BORDER_W * 2, 360 - TITLE_BAR_H - BORDER_W * 2));
        w.borderless = true;
        assert_eq!(w.client_origin(), (10, 20));
        assert_eq!(w.client_size(), (640, 360));
    }
}
