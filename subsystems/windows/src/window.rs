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
            dirty_paint: false,
            surface_id: 0,
        }
    }

    #[inline]
    fn client_origin(&self) -> (i32, i32) {
        (self.x + BORDER_W, self.y + TITLE_BAR_H + BORDER_W)
    }

    #[inline]
    fn client_size(&self) -> (i32, i32) {
        (
            (self.w - BORDER_W * 2).max(1),
            (self.h - TITLE_BAR_H - BORDER_W * 2).max(1),
        )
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
    if win.visible {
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
