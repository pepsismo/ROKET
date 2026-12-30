//! ABI-neutral 2D graphical compositor with backbuffered window surfaces,
//! z-order hit-testing, title-bar dragging, close buttons, and live software cursor.

use alloc::vec;
use alloc::vec::Vec;

use crate::drivers::virtio_gpu;
use crate::error::KernelError;
use crate::sync::spinlock::SpinLock;

const MAX_SURFACES: usize = 8;
const TITLE_BAR_H: i32 = 22;
const BORDER_W: i32 = 3;

const CURSOR_W: usize = 12;
const CURSOR_H: usize = 18;

/// Classic arrow cursor bitmap: 0 = transparent, 1 = black outline, 2 = white fill.
#[rustfmt::skip]
const CURSOR_BITMAP: [[u8; CURSOR_W]; CURSOR_H] = [
    [1,0,0,0,0,0,0,0,0,0,0,0],
    [1,1,0,0,0,0,0,0,0,0,0,0],
    [1,2,1,0,0,0,0,0,0,0,0,0],
    [1,2,2,1,0,0,0,0,0,0,0,0],
    [1,2,2,2,1,0,0,0,0,0,0,0],
    [1,2,2,2,2,1,0,0,0,0,0,0],
    [1,2,2,2,2,2,1,0,0,0,0,0],
    [1,2,2,2,2,2,2,1,0,0,0,0],
    [1,2,2,2,2,2,2,2,1,0,0,0],
    [1,2,2,2,2,2,2,2,2,1,0,0],
    [1,2,2,2,2,2,1,1,1,1,1,0],
    [1,2,2,1,2,2,1,0,0,0,0,0],
    [1,2,1,0,1,2,2,1,0,0,0,0],
    [1,1,0,0,1,2,2,1,0,0,0,0],
    [1,0,0,0,0,1,2,2,1,0,0,0],
    [0,0,0,0,0,1,2,2,1,0,0,0],
    [0,0,0,0,0,0,1,1,0,0,0,0],
    [0,0,0,0,0,0,0,0,0,0,0,0],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitRegion {
    TitleBar,
    CloseButton,
    Client,
}

struct Surface {
    id: u32,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    visible: bool,
    z_order: u32,
    close_requested: bool,
    bg_rgb: u32,
    title: [u8; 64],
    title_len: usize,
    pixels: Vec<u32>,
}

impl Surface {
    fn put_pixel(&mut self, px: i32, py: i32, rgb: u32) {
        if px < 0 || py < 0 || px >= self.w as i32 || py >= self.h as i32 {
            return;
        }
        let idx = (py as usize) * (self.w as usize) + (px as usize);
        if let Some(slot) = self.pixels.get_mut(idx) {
            *slot = rgb;
        }
    }

    fn fill_local(&mut self, x: i32, y: i32, w: i32, h: i32, rgb: u32) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = x.saturating_add(w).min(self.w as i32);
        let y1 = y.saturating_add(h).min(self.h as i32);
        for py in y0..y1 {
            let row = (py as usize) * (self.w as usize);
            for px in x0..x1 {
                self.pixels[row + px as usize] = rgb;
            }
        }
    }

    fn paint_chrome(&mut self) {
        let w = self.w as i32;
        let h = self.h as i32;
        self.fill_local(0, 0, w, h, 0x00CBD5E1);
        if w > BORDER_W * 2 && h > TITLE_BAR_H {
            let tb_w = w - BORDER_W * 2;
            self.fill_local(BORDER_W, BORDER_W, tb_w, TITLE_BAR_H - BORDER_W, 0x000058B4);
            if tb_w > 20 {
                self.fill_local(BORDER_W + tb_w - 16, BORDER_W + 3, 12, 12, 0x00DC3C3C);
            }
            let title_copy = self.title;
            let title_len = self.title_len;
            for (i, &b) in title_copy[..title_len].iter().enumerate() {
                let gx = BORDER_W + 6 + (i as i32) * 8;
                if gx + 8 >= BORDER_W + tb_w - 20 {
                    break;
                }
                let glyph = crate::drivers::fb_console::glyph_for(b);
                for (row, &bits) in glyph.iter().enumerate() {
                    for col in 0..8usize {
                        if (bits & (1u8 << col)) != 0 {
                            self.put_pixel(gx + col as i32, BORDER_W + 5 + row as i32, 0x00FF_FFFF);
                        }
                    }
                }
            }
            self.fill_local(
                BORDER_W,
                TITLE_BAR_H + BORDER_W,
                tb_w,
                (h - TITLE_BAR_H - BORDER_W * 2).max(0),
                self.bg_rgb,
            );
        }
    }

    fn close_button_rect(&self) -> (i32, i32, i32, i32) {
        let tb_w = self.w as i32 - BORDER_W * 2;
        (self.x + BORDER_W + tb_w - 16, self.y + BORDER_W + 3, 12, 12)
    }

    fn hit_test(&self, mx: i32, my: i32) -> Option<HitRegion> {
        if !self.visible
            || mx < self.x
            || my < self.y
            || mx >= self.x + self.w as i32
            || my >= self.y + self.h as i32
        {
            return None;
        }
        let (cx, cy, cw, ch) = self.close_button_rect();
        if mx >= cx && mx < cx + cw && my >= cy && my < cy + ch {
            return Some(HitRegion::CloseButton);
        }
        if my < self.y + TITLE_BAR_H + BORDER_W {
            return Some(HitRegion::TitleBar);
        }
        Some(HitRegion::Client)
    }
}

struct CompositorState {
    fb_w: u32,
    fb_h: u32,
    next_id: u32,
    next_z: u32,
    surfaces: [Option<Surface>; MAX_SURFACES],
    cursor_x: i32,
    cursor_y: i32,
    cursor_drawn: bool,
    cursor_saved: [u32; CURSOR_W * CURSOR_H],
    saved_x: i32,
    saved_y: i32,
    dragging_id: Option<u32>,
    drag_off_x: i32,
    drag_off_y: i32,
    last_buttons: u8,
}

impl CompositorState {
    const fn empty() -> Self {
        const NONE: Option<Surface> = None;
        Self {
            fb_w: 0,
            fb_h: 0,
            next_id: 1,
            next_z: 1,
            surfaces: [NONE; MAX_SURFACES],
            cursor_x: 320,
            cursor_y: 180,
            cursor_drawn: false,
            cursor_saved: [0; CURSOR_W * CURSOR_H],
            saved_x: 0,
            saved_y: 0,
            dragging_id: None,
            drag_off_x: 0,
            drag_off_y: 0,
            last_buttons: 0,
        }
    }

    fn hide_cursor(&mut self) {
        if !self.cursor_drawn || self.fb_w == 0 {
            return;
        }
        let sx = self.saved_x.max(0) as u32;
        let sy = self.saved_y.max(0) as u32;
        let cw = (CURSOR_W as u32).min(self.fb_w.saturating_sub(sx));
        let ch = (CURSOR_H as u32).min(self.fb_h.saturating_sub(sy));
        if cw > 0 && ch > 0 {
            virtio_gpu::blit_rect(sx, sy, cw, ch, &self.cursor_saved[..(cw * ch) as usize]);
            virtio_gpu::flush_lines(sy, ch);
        }
        self.cursor_drawn = false;
    }

    fn show_cursor(&mut self, x: i32, y: i32) {
        if self.fb_w == 0 || self.fb_h == 0 {
            return;
        }
        let cx = x.clamp(0, self.fb_w as i32 - 1);
        let cy = y.clamp(0, self.fb_h as i32 - 1);
        let ux = cx as u32;
        let uy = cy as u32;
        let cw = (CURSOR_W as u32).min(self.fb_w.saturating_sub(ux));
        let ch = (CURSOR_H as u32).min(self.fb_h.saturating_sub(uy));
        if cw == 0 || ch == 0 {
            return;
        }

        let count = (cw * ch) as usize;
        virtio_gpu::read_rect(ux, uy, cw, ch, &mut self.cursor_saved[..count]);
        let mut frame = [0u32; CURSOR_W * CURSOR_H];
        frame[..count].copy_from_slice(&self.cursor_saved[..count]);

        for row in 0..ch as usize {
            for col in 0..cw as usize {
                match CURSOR_BITMAP[row][col] {
                    1 => frame[row * cw as usize + col] = 0x0000_0000,
                    2 => frame[row * cw as usize + col] = 0x00FF_FFFF,
                    _ => {}
                }
            }
        }
        virtio_gpu::blit_rect(ux, uy, cw, ch, &frame[..count]);
        virtio_gpu::flush_lines(uy, ch);
        self.saved_x = cx;
        self.saved_y = cy;
        self.cursor_x = cx;
        self.cursor_y = cy;
        self.cursor_drawn = true;
    }

    fn composite_surface(&self, s: &Surface) {
        if !s.visible || self.fb_w == 0 || self.fb_h == 0 {
            return;
        }
        let sx = s.x.max(0) as u32;
        let sy = s.y.max(0) as u32;
        let max_w = s.w.min(self.fb_w.saturating_sub(sx));
        let max_h = s.h.min(self.fb_h.saturating_sub(sy));
        if max_w == 0 || max_h == 0 {
            return;
        }
        if max_w == s.w {
            virtio_gpu::blit_rect(sx, sy, max_w, max_h, &s.pixels[..(max_w * max_h) as usize]);
        } else {
            let mut row_buf = vec![0u32; max_w as usize];
            for row in 0..max_h as usize {
                let src_start = row * s.w as usize;
                row_buf.copy_from_slice(&s.pixels[src_start..src_start + max_w as usize]);
                virtio_gpu::blit_rect(sx, sy + row as u32, max_w, 1, &row_buf);
            }
        }
        virtio_gpu::flush_lines(sy, max_h);
    }

    fn composite_all(&mut self) {
        let was_cursor = self.cursor_drawn;
        if was_cursor {
            self.hide_cursor();
        }
        let mut order: [(u32, usize); MAX_SURFACES] = [(0, 0); MAX_SURFACES];
        let mut count = 0usize;
        for (idx, slot) in self.surfaces.iter().enumerate() {
            if let Some(s) = slot
                && s.visible
            {
                order[count] = (s.z_order, idx);
                count += 1;
            }
        }
        for i in 0..count {
            for j in (i + 1)..count {
                if order[j].0 < order[i].0 {
                    order.swap(i, j);
                }
            }
        }
        for &(_, idx) in &order[..count] {
            if let Some(ref s) = self.surfaces[idx] {
                self.composite_surface(s);
            }
        }
        if was_cursor {
            self.show_cursor(self.cursor_x, self.cursor_y);
        }
    }

    fn hit_test_top(&self, x: i32, y: i32) -> Option<(u32, HitRegion, usize)> {
        let mut best: Option<(u32, u32, HitRegion, usize)> = None;
        for (idx, slot) in self.surfaces.iter().enumerate() {
            let Some(s) = slot else { continue };
            if let Some(region) = s.hit_test(x, y) {
                if best.is_none_or(|(bz, _, _, _)| s.z_order >= bz) {
                    best = Some((s.z_order, s.id, region, idx));
                }
            }
        }
        best.map(|(_, id, region, idx)| (id, region, idx))
    }

    fn raise_idx(&mut self, idx: usize) {
        let z = self.next_z;
        self.next_z = self.next_z.wrapping_add(1);
        if let Some(s) = self.surfaces[idx].as_mut() {
            s.z_order = z;
        }
    }
}

static COMPOSITOR: SpinLock<CompositorState> = SpinLock::new(CompositorState::empty());

pub fn init(fb_w: u32, fb_h: u32) {
    let mut c = COMPOSITOR.lock_irqsave();
    c.fb_w = fb_w;
    c.fb_h = fb_h;
    c.cursor_x = (fb_w / 2) as i32;
    c.cursor_y = (fb_h / 2) as i32;
    c.cursor_drawn = false;
}

pub fn create_surface(
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    bg_rgb: u32,
    title: &[u8],
) -> Result<u32, KernelError> {
    let mut c = COMPOSITOR.lock_irqsave();
    let Some(slot_idx) = c.surfaces.iter().position(|s| s.is_none()) else {
        return Err(KernelError::OutOfMemory);
    };
    let clamped_w = w.clamp(16, 640);
    let clamped_h = h.clamp(16, 360);
    let pixel_count = (clamped_w as usize)
        .checked_mul(clamped_h as usize)
        .ok_or(KernelError::OutOfMemory)?;
    let mut tbuf = [0u8; 64];
    let tlen = title.len().min(64);
    tbuf[..tlen].copy_from_slice(&title[..tlen]);

    let id = c.next_id;
    c.next_id = c.next_id.wrapping_add(1);
    let z = c.next_z;
    c.next_z = c.next_z.wrapping_add(1);

    let mut surf = Surface {
        id,
        x,
        y,
        w: clamped_w,
        h: clamped_h,
        visible: true,
        z_order: z,
        close_requested: false,
        bg_rgb,
        title: tbuf,
        title_len: tlen,
        pixels: vec![bg_rgb; pixel_count],
    };
    surf.paint_chrome();
    c.surfaces[slot_idx] = Some(surf);
    c.composite_all();
    Ok(id)
}

pub fn destroy_surface(id: u32) {
    let mut c = COMPOSITOR.lock_irqsave();
    let mut removed = false;
    for slot in c.surfaces.iter_mut() {
        if slot.as_ref().is_some_and(|s| s.id == id) {
            *slot = None;
            removed = true;
            break;
        }
    }
    if removed {
        if c.dragging_id == Some(id) {
            c.dragging_id = None;
        }
        c.composite_all();
    }
}

pub fn surface_fill_rect(id: u32, x: i32, y: i32, w: i32, h: i32, rgb: u32) -> Result<(), KernelError> {
    let mut c = COMPOSITOR.lock_irqsave();
    let Some(slot_idx) = c.surfaces.iter().position(|s| s.as_ref().is_some_and(|v| v.id == id)) else {
        return Err(KernelError::NotFound);
    };
    if let Some(s) = c.surfaces[slot_idx].as_mut() {
        s.fill_local(BORDER_W + x, TITLE_BAR_H + BORDER_W + y, w, h, rgb);
    }
    c.composite_all();
    Ok(())
}

pub fn surface_draw_text(
    id: u32,
    x: i32,
    y: i32,
    text: &[u8],
    fg: u32,
    bg: Option<u32>,
) -> Result<(), KernelError> {
    let mut c = COMPOSITOR.lock_irqsave();
    let Some(slot_idx) = c.surfaces.iter().position(|s| s.as_ref().is_some_and(|v| v.id == id)) else {
        return Err(KernelError::NotFound);
    };
    if let Some(s) = c.surfaces[slot_idx].as_mut() {
        let base_x = BORDER_W + x;
        let base_y = TITLE_BAR_H + BORDER_W + y;
        for (i, &b) in text.iter().enumerate() {
            let gx = base_x + (i as i32) * 8;
            if let Some(bg_rgb) = bg {
                s.fill_local(gx, base_y, 8, 8, bg_rgb);
            }
            let glyph = crate::drivers::fb_console::glyph_for(b);
            for (row, &bits) in glyph.iter().enumerate() {
                for col in 0..8usize {
                    if (bits & (1u8 << col)) != 0 {
                        s.put_pixel(gx + col as i32, base_y + row as i32, fg);
                    }
                }
            }
        }
    }
    c.composite_all();
    Ok(())
}

pub fn put_surface_pixel(id: u32, x: i32, y: i32, rgb: u32) -> Result<(), KernelError> {
    let mut c = COMPOSITOR.lock_irqsave();
    let Some(slot_idx) = c.surfaces.iter().position(|s| s.as_ref().is_some_and(|v| v.id == id)) else {
        return Err(KernelError::NotFound);
    };
    if let Some(s) = c.surfaces[slot_idx].as_mut() {
        let cx = BORDER_W + x;
        let cy = TITLE_BAR_H + BORDER_W + y;
        if cx >= BORDER_W
            && cy >= TITLE_BAR_H + BORDER_W
            && cx < (s.w as i32) - BORDER_W
            && cy < (s.h as i32) - BORDER_W
        {
            s.put_pixel(cx, cy, rgb);
        }
    }
    c.composite_all();
    Ok(())
}

pub fn draw_surface_line(
    id: u32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    rgb: u32,
) -> Result<(), KernelError> {
    let mut c = COMPOSITOR.lock_irqsave();
    let Some(slot_idx) = c.surfaces.iter().position(|s| s.as_ref().is_some_and(|v| v.id == id)) else {
        return Err(KernelError::NotFound);
    };
    if let Some(s) = c.surfaces[slot_idx].as_mut() {
        let min_x = BORDER_W;
        let min_y = TITLE_BAR_H + BORDER_W;
        let max_x = (s.w as i32) - BORDER_W;
        let max_y = (s.h as i32) - BORDER_W;
        let mut cx = min_x + x0;
        let mut cy = min_y + y0;
        let ex = min_x + x1;
        let ey = min_y + y1;
        let dx = (ex - cx).abs();
        let sx = if cx < ex { 1 } else { -1 };
        let dy = -(ey - cy).abs();
        let sy = if cy < ey { 1 } else { -1 };
        let mut err = dx + dy;
        let mut steps = 0usize;
        while steps < 8192 {
            if cx >= min_x && cy >= min_y && cx < max_x && cy < max_y {
                s.put_pixel(cx, cy, rgb);
            }
            if cx == ex && cy == ey {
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
            steps += 1;
        }
    }
    c.composite_all();
    Ok(())
}

pub fn blit_surface_rect(
    id: u32,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    pixels: &[u32],
) -> Result<(), KernelError> {
    let mut c = COMPOSITOR.lock_irqsave();
    let Some(slot_idx) = c.surfaces.iter().position(|s| s.as_ref().is_some_and(|v| v.id == id)) else {
        return Err(KernelError::NotFound);
    };
    if let Some(s) = c.surfaces[slot_idx].as_mut() {
        let min_x = BORDER_W;
        let min_y = TITLE_BAR_H + BORDER_W;
        let max_x = (s.w as i32) - BORDER_W;
        let max_y = (s.h as i32) - BORDER_W;
        let uw = w as usize;
        for row in 0..h as usize {
            let py = min_y + y + row as i32;
            if py < min_y || py >= max_y {
                continue;
            }
            for col in 0..uw {
                let px = min_x + x + col as i32;
                if px < min_x || px >= max_x {
                    continue;
                }
                let idx = row * uw + col;
                if let Some(&rgb) = pixels.get(idx) {
                    s.put_pixel(px, py, rgb & 0x00FF_FFFF);
                }
            }
        }
    }
    c.composite_all();
    Ok(())
}

/// Returns a packed little-endian snapshot of visible surfaces sorted by ascending `z_order`:
/// `[count: u32]` followed by `[id: u32, x: i32, y: i32, w: u32, h: u32, z_order: u32, pixels...]`
pub fn snapshot_visible_surfaces() -> Vec<u8> {
    let c = COMPOSITOR.lock_irqsave();
    let mut list: Vec<&Surface> = c.surfaces.iter().flatten().filter(|s| s.visible).collect();
    list.sort_by_key(|s| s.z_order);

    let mut total_bytes = 4usize;
    for s in &list {
        total_bytes = total_bytes
            .saturating_add(24)
            .saturating_add(s.pixels.len().saturating_mul(4));
    }
    let mut out = Vec::with_capacity(total_bytes);
    out.extend_from_slice(&(list.len() as u32).to_le_bytes());
    for s in list {
        out.extend_from_slice(&s.id.to_le_bytes());
        out.extend_from_slice(&s.x.to_le_bytes());
        out.extend_from_slice(&s.y.to_le_bytes());
        out.extend_from_slice(&s.w.to_le_bytes());
        out.extend_from_slice(&s.h.to_le_bytes());
        out.extend_from_slice(&s.z_order.to_le_bytes());
        for &px in &s.pixels {
            out.extend_from_slice(&px.to_le_bytes());
        }
    }
    out
}

/// Processes a neutral pointer/action command injected from userland compositor bridge.
/// `kind == 1`: pointer update `(x, y, buttons = arg as u8)` without kernel cursor overlay.
/// `kind == 2`: request close on surface `id = arg`.
pub fn inject_pointer_event(kind: u32, arg: u32, x: i32, y: i32) {
    let mut c = COMPOSITOR.lock_irqsave();
    match kind {
        1 => {
            let buttons = arg as u8;
            let prev_btns = c.last_buttons;
            let left_down = (buttons & 1) != 0;
            let left_pressed = left_down && (prev_btns & 1) == 0;
            let left_released = !left_down && (prev_btns & 1) != 0;
            c.last_buttons = buttons;
            if left_pressed {
                if let Some((id, region, idx)) = c.hit_test_top(x, y) {
                    c.raise_idx(idx);
                    match region {
                        HitRegion::CloseButton => {
                            if let Some(s) = c.surfaces[idx].as_mut() {
                                s.close_requested = true;
                            }
                        }
                        HitRegion::TitleBar => {
                            if let Some((sx, sy)) = c.surfaces[idx].as_ref().map(|s| (s.x, s.y)) {
                                c.dragging_id = Some(id);
                                c.drag_off_x = x - sx;
                                c.drag_off_y = y - sy;
                            }
                        }
                        HitRegion::Client => {}
                    }
                    c.composite_all();
                }
            } else if left_down {
                if let Some(drag_id) = c.dragging_id {
                    let nx = x - c.drag_off_x;
                    let ny = y - c.drag_off_y;
                    if let Some(s) = c.surfaces.iter_mut().flatten().find(|s| s.id == drag_id) {
                        s.x = nx;
                        s.y = ny;
                    }
                    c.composite_all();
                }
            } else if left_released {
                c.dragging_id = None;
            }
        }
        2 => {
            if let Some(s) = c.surfaces.iter_mut().flatten().find(|s| s.id == arg) {
                s.close_requested = true;
            }
        }
        _ => {}
    }
}

/// Neutral `/dev/roket-surfaces` bridge object exposed to userland compositors.
pub struct SurfacesBridgeObject;

impl crate::object::KernelObject for SurfacesBridgeObject {
    fn kind(&self) -> crate::object::ObjectKind {
        crate::object::ObjectKind::File
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        self.pread(0, buf)
    }

    fn pread(&self, offset: u64, buf: &mut [u8]) -> Result<usize, KernelError> {
        let snap = snapshot_visible_surfaces();
        let off = offset as usize;
        if off >= snap.len() {
            return Ok(0);
        }
        let n = (snap.len() - off).min(buf.len());
        buf[..n].copy_from_slice(&snap[off..off + n]);
        Ok(n)
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        if buf.len() < 16 {
            return Err(KernelError::InvalidArgument);
        }
        let kind = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
        let arg = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
        let x = i32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]);
        let y = i32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]);
        inject_pointer_event(kind, arg, x, y);
        Ok(16)
    }

    fn is_writable_file(&self) -> bool {
        true
    }
}

pub fn hit_test(x: i32, y: i32) -> Option<(u32, HitRegion)> {
    COMPOSITOR.lock_irqsave().hit_test_top(x, y).map(|(id, r, _)| (id, r))
}

pub fn raise_surface(id: u32) {
    let mut c = COMPOSITOR.lock_irqsave();
    if let Some(idx) = c.surfaces.iter().position(|s| s.as_ref().is_some_and(|v| v.id == id)) {
        c.raise_idx(idx);
        c.composite_all();
    }
}

#[allow(dead_code)]
pub fn move_surface(id: u32, new_x: i32, new_y: i32) {
    let mut c = COMPOSITOR.lock_irqsave();
    if let Some(s) = c.surfaces.iter_mut().flatten().find(|s| s.id == id) {
        s.x = new_x;
        s.y = new_y;
    }
    c.composite_all();
}

pub fn take_close_requested(id: u32) -> bool {
    let mut c = COMPOSITOR.lock_irqsave();
    for s in c.surfaces.iter_mut().flatten() {
        if s.id == id {
            let req = s.close_requested;
            s.close_requested = false;
            return req;
        }
    }
    false
}

/// Processes a pointer position/button update: updates live cursor, handles
/// window raise on click, title-bar dragging, and close-button requests.
pub fn on_mouse_update(x: i32, y: i32, buttons: u8) {
    let mut c = COMPOSITOR.lock_irqsave();
    let prev_btns = c.last_buttons;
    let left_down = (buttons & 1) != 0;
    let left_pressed = left_down && (prev_btns & 1) == 0;
    let left_released = !left_down && (prev_btns & 1) != 0;
    c.last_buttons = buttons;

    if left_pressed {
        if let Some((id, region, idx)) = c.hit_test_top(x, y) {
            c.raise_idx(idx);
            match region {
                HitRegion::CloseButton => {
                    if let Some(s) = c.surfaces[idx].as_mut() {
                        s.close_requested = true;
                    }
                }
                HitRegion::TitleBar => {
                    if let Some((sx, sy)) = c.surfaces[idx].as_ref().map(|s| (s.x, s.y)) {
                        c.dragging_id = Some(id);
                        c.drag_off_x = x - sx;
                        c.drag_off_y = y - sy;
                    }
                }
                HitRegion::Client => {}
            }
            c.composite_all();
        }
    } else if left_down {
        if let Some(drag_id) = c.dragging_id {
            let nx = x - c.drag_off_x;
            let ny = y - c.drag_off_y;
            if let Some(s) = c.surfaces.iter_mut().flatten().find(|s| s.id == drag_id) {
                s.x = nx;
                s.y = ny;
            }
            c.composite_all();
        }
    } else if left_released {
        c.dragging_id = None;
    }

    if c.cursor_drawn {
        c.hide_cursor();
    }
    c.show_cursor(x, y);
}

pub fn hide_cursor() {
    COMPOSITOR.lock_irqsave().hide_cursor();
}

/// Self-test: validates surfaces, z-order hit-testing, raise, drag, close button,
/// and software cursor save/restore, leaving the console clean afterwards.
pub fn self_test() -> Result<(), KernelError> {
    let s1 = create_surface(420, 40, 140, 90, 0x00F2_F5FA, b"WinA")?;
    let s2 = create_surface(450, 60, 140, 90, 0x00E2_E8F0, b"WinB")?;

    // Overlap point belongs to s2 initially (higher z-order).
    if hit_test(470, 90) != Some((s2, HitRegion::Client)) {
        destroy_surface(s2);
        destroy_surface(s1);
        return Err(KernelError::IoError);
    }

    // Raise s1 -> now s1 wins hit-test at overlap point.
    raise_surface(s1);
    if hit_test(470, 90) != Some((s1, HitRegion::Client)) {
        destroy_surface(s2);
        destroy_surface(s1);
        return Err(KernelError::IoError);
    }

    // Drag s1 by title bar to (400, 30).
    on_mouse_update(450, 50, 1);
    on_mouse_update(430, 40, 1);
    on_mouse_update(430, 40, 0);
    if hit_test(405, 45) != Some((s1, HitRegion::TitleBar)) {
        destroy_surface(s2);
        destroy_surface(s1);
        return Err(KernelError::IoError);
    }

    // Click s1 close button.
    let close_x = 400 + 140 - BORDER_W - 10;
    let close_y = 30 + BORDER_W + 8;
    on_mouse_update(close_x, close_y, 1);
    on_mouse_update(close_x, close_y, 0);
    if !take_close_requested(s1) {
        destroy_surface(s2);
        destroy_surface(s1);
        return Err(KernelError::IoError);
    }

    hide_cursor();
    destroy_surface(s2);
    destroy_surface(s1);
    Ok(())
}
