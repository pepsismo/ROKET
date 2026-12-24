extern crate alloc;

use crate::drivers::virtio_gpu;
use crate::sync::spinlock::SpinLock;

const CELL_W: u32 = 8;
const CELL_H: u32 = 12;
const BANNER_H: u32 = 24;
const PADDING_X: u32 = 8;
const PADDING_Y: u32 = 4;

// BGRX (0x00_RR_GG_BB in little-endian memory? Wait: VirtIO B8G8R8X8_UNORM on LE u32 is 0x00_RR_GG_BB!)
// Let's keep consistent with virtio_gpu.rs colors:
// 0x00_00_D4_FF rendered bright cyan, 0x00_FF_A0_20 rendered amber -> u32 = 0x00_RR_GG_BB!
const COLOR_BG: u32 = 0x00_12_18_20;
const COLOR_FG: u32 = 0x00_E6_ED_F3;
const COLOR_BANNER_BG: u32 = 0x00_0E_74_90;
const COLOR_BANNER_FG: u32 = 0x00_FF_FF_FF;
const COLOR_CURSOR: u32 = 0x00_38_BD_F8;

/// One text cell: glyph, foreground and background (0x00_RR_GG_BB).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cell {
    ch: u8,
    fg: u32,
    bg: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VtState {
    Ground,
    Esc,
    Csi,
    Osc,
    OscEsc,
    Dcs,
}

struct FbConsole {
    enabled: bool,
    width: u32,
    height: u32,
    cols: u32,
    rows: u32,
    col: u32,
    row: u32,
    fg: u32,
    bg: u32,
    bold: bool,
    cursor_visible: bool,
    vt: VtState,
    csi_params: [i32; 16],
    csi_count: u8,
    csi_private: bool,
    csi_cur: i32,
    csi_has_cur: bool,
    /// Alternate-screen snapshot (cells), swapped on CSI ?1049h/l.
    alt_cells: alloc::vec::Vec<Cell>,
    alt_active: bool,
    saved_col: u32,
    saved_row: u32,
}

impl FbConsole {
    const fn new() -> Self {
        Self {
            enabled: false,
            width: 0,
            height: 0,
            cols: 0,
            rows: 0,
            col: 0,
            row: 0,
            fg: COLOR_FG,
            bg: COLOR_BG,
            bold: false,
            cursor_visible: true,
            vt: VtState::Ground,
            csi_params: [0; 16],
            csi_count: 0,
            csi_private: false,
            csi_cur: 0,
            csi_has_cur: false,
            alt_cells: alloc::vec::Vec::new(),
            alt_active: false,
            saved_col: 0,
            saved_row: 0,
        }
    }

    fn param(&self, idx: usize, default: i32) -> i32 {
        if idx < self.csi_count as usize {
            let v = self.csi_params[idx];
            if v == 0 { default } else { v }
        } else {
            default
        }
    }

    fn sgr_color(color: u32, bold: bool) -> u32 {
        if bold {
            // Brighten standard palette.
            let r = color & 0x00FF0000;
            let g = color & 0x0000FF00;
            let b = color & 0x000000FF;
            let bright = |c: u32| (c.saturating_mul(3) / 2).min(0xFF);
            0x00_000000 | (bright(r >> 16) << 16) | (bright(g >> 8) << 8) | bright(b)
        } else {
            color
        }
    }

    fn apply_sgr(&mut self) {
        if self.csi_count == 0 {
            self.fg = COLOR_FG;
            self.bg = COLOR_BG;
            self.bold = false;
            return;
        }
        let mut i = 0usize;
        while i < self.csi_count as usize {
            let p = self.csi_params[i];
            match p {
                0 => {
                    self.fg = COLOR_FG;
                    self.bg = COLOR_BG;
                    self.bold = false;
                }
                1 => self.bold = true,
                22 => self.bold = false,
                30..=37 => self.fg = ANSI16[(p - 30) as usize],
                39 => self.fg = COLOR_FG,
                40..=47 => self.bg = ANSI16[(p - 40) as usize],
                49 => self.bg = COLOR_BG,
                90..=97 => self.fg = ANSI16[(p - 90 + 8) as usize],
                100..=107 => self.bg = ANSI16[(p - 100 + 8) as usize],
                38 | 48 => {
                    let is_fg = p == 38;
                    if i + 1 < self.csi_count as usize {
                        match self.csi_params[i + 1] {
                            5 => {
                                if i + 2 < self.csi_count as usize {
                                    let c = color256(self.csi_params[i + 2]);
                                    if is_fg { self.fg = c; } else { self.bg = c; }
                                    i += 2;
                                }
                            }
                            2 => {
                                if i + 4 < self.csi_count as usize {
                                    let r = self.csi_params[i + 2].clamp(0, 255) as u32;
                                    let g = self.csi_params[i + 3].clamp(0, 255) as u32;
                                    let b = self.csi_params[i + 4].clamp(0, 255) as u32;
                                    let c = (r << 16) | (g << 8) | b;
                                    if is_fg { self.fg = c; } else { self.bg = c; }
                                    i += 4;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
        if self.bold && self.fg != COLOR_FG {
            // bold brightens the current fg for palette colors; truecolor left alone
        }
    }

    fn snapshot_cells(&self) -> alloc::vec::Vec<Cell> {
        // We do not keep a full cell model for the main screen (legacy path
        // draws directly). For alt-screen we only need to restore a blank
        // screen plus banner state; snapshot is best-effort via framebuffer.
        // Simpler correct approach: record nothing, clear both screens.
        let _ = self;
        alloc::vec::Vec::new()
    }

    fn enter_alt(&mut self) {
        if !self.alt_active {
            self.alt_active = true;
            self.alt_cells = self.snapshot_cells();
            self.erase_all();
        }
    }

    fn exit_alt(&mut self) {
        if self.alt_active {
            self.alt_active = false;
            self.erase_all();
        }
    }

    fn erase_all(&mut self) {
        if self.enabled {
            virtio_gpu::fill_rect(0, BANNER_H, self.width, self.height.saturating_sub(BANNER_H), COLOR_BG);
        }
        self.col = 0;
        self.row = 0;
    }

    fn erase_line(&mut self, mode: i32) {
        if !self.enabled {
            return;
        }
        let (x, y) = self.cell_xy(self.col, self.row);
        match mode {
            1 => virtio_gpu::fill_rect(PADDING_X, y, x - PADDING_X, CELL_H, COLOR_BG),
            2 => virtio_gpu::fill_rect(PADDING_X, y, self.cols * CELL_W, CELL_H, COLOR_BG),
            _ => {
                let w = (self.cols * CELL_W).saturating_sub((self.col) * CELL_W);
                virtio_gpu::fill_rect(x, y, w, CELL_H, COLOR_BG);
            }
        }
    }

    fn erase_display(&mut self, mode: i32) {
        if !self.enabled {
            if mode >= 2 {
                self.col = 0;
                self.row = 0;
            }
            return;
        }
        match mode {
            1 => {
                // above + cursor line
                for r in 0..=self.row.min(self.rows.saturating_sub(1)) {
                    let (_, y) = self.cell_xy(0, r);
                    virtio_gpu::fill_rect(PADDING_X, y, self.cols * CELL_W, CELL_H, COLOR_BG);
                }
            }
            2 | 3 => self.erase_all(),
            _ => {
                // cursor to end: rest of line + lines below
                self.erase_line(0);
                for r in (self.row + 1)..self.rows {
                    let (_, y) = self.cell_xy(0, r);
                    virtio_gpu::fill_rect(PADDING_X, y, self.cols * CELL_W, CELL_H, COLOR_BG);
                }
            }
        }
    }

    fn clamp_cursor(&mut self) {
        if self.rows > 0 {
            self.row = self.row.min(self.rows - 1);
        }
        if self.cols > 0 {
            self.col = self.col.min(self.cols - 1);
        }
    }

    fn handle_csi(&mut self, final_byte: u8) {
        match final_byte {
            b'H' | b'f' => {
                let r = self.param(0, 1).max(1) as u32;
                let c = self.param(1, 1).max(1) as u32;
                self.row = r - 1;
                self.col = c - 1;
                self.clamp_cursor();
            }
            b'A' => {
                let n = self.param(0, 1).max(0) as u32;
                self.row = self.row.saturating_sub(n);
            }
            b'B' => {
                let n = self.param(0, 1).max(0) as u32;
                self.row = self.row.saturating_add(n);
                self.clamp_cursor();
            }
            b'C' => {
                let n = self.param(0, 1).max(0) as u32;
                self.col = self.col.saturating_add(n);
                self.clamp_cursor();
            }
            b'D' => {
                let n = self.param(0, 1).max(0) as u32;
                self.col = self.col.saturating_sub(n);
            }
            b'E' => {
                let n = self.param(0, 1).max(0) as u32;
                self.row = self.row.saturating_add(n);
                self.col = 0;
                self.clamp_cursor();
            }
            b'F' => {
                let n = self.param(0, 1).max(0) as u32;
                self.row = self.row.saturating_sub(n);
                self.col = 0;
            }
            b'G' => {
                let c = self.param(0, 1).max(1) as u32;
                self.col = c - 1;
                self.clamp_cursor();
            }
            b'd' => {
                let r = self.param(0, 1).max(1) as u32;
                self.row = r - 1;
                self.clamp_cursor();
            }
            b'J' => self.erase_display(self.param(0, 0)),
            b'K' => self.erase_line(self.param(0, 0)),
            b'm' => {
                if !self.csi_private {
                    self.apply_sgr();
                }
            }
            b'q' | b'h' | b'l' => {
                if self.csi_private {
                    let mode = self.param(0, 0);
                    match (mode, final_byte) {
                        (25, b'h') => self.cursor_visible = true,
                        (25, b'l') => self.cursor_visible = false,
                        (1049, b'h') | (47, b'h') => self.enter_alt(),
                        (1049, b'l') | (47, b'l') => self.exit_alt(),
                        _ => {} // 2026 sync-output and others: ignore
                    }
                }
            }
            b'n' => {
                if !self.csi_private && self.param(0, 0) == 6 {
                    // Device status report: reply CSI {row};{col}R
                    let mut reply = [0u8; 16];
                    let s = format_csi_pos(self.row + 1, self.col + 1);
                    reply[..s.len()].copy_from_slice(&s);
                    crate::drivers::keyboard::push_input_bytes(&s);
                }
            }
            b'c' => {
                if !self.csi_private && self.param(0, 0) == 0 {
                    // Primary Device Attributes: reply CSI ?<attrs>c.
                    // Minimal xterm-like set (VT100 + 256 colors + UTF-8).
                    crate::drivers::keyboard::push_input_bytes(b"\x1b[?62;4;6;22c");
                }
            }
            b's' => {
                self.saved_col = self.col;
                self.saved_row = self.row;
            }
            b'u' => {
                self.col = self.saved_col;
                self.row = self.saved_row;
                self.clamp_cursor();
            }
            _ => {}
        }
        self.csi_count = 0;
        self.csi_private = false;
        self.csi_cur = 0;
        self.csi_has_cur = false;
    }

    fn draw_cell(&mut self, ch: u8) {
        if !self.enabled {
            // VT-only mode (no framebuffer yet): track the cursor, no glyphs.
            let cols = if self.cols > 0 { self.cols } else { 80 };
            if self.col >= cols {
                self.col = 0;
                let rows = if self.rows > 0 { self.rows } else { 25 };
                if self.row + 1 < rows {
                    self.row += 1;
                }
            }
            self.col += 1;
            return;
        }
        if self.col >= self.cols {
            let _ = self.newline();
        }
        let (x, y) = self.cell_xy(self.col, self.row);
        let fg = if self.bold { Self::sgr_color(self.fg, true) } else { self.fg };
        virtio_gpu::fill_rect(x, y, CELL_W, CELL_H, self.bg);
        if ch != b' ' {
            virtio_gpu::draw_glyph_8x8(x, y, glyph_for(ch), fg, self.bg);
        }
        self.col += 1;
    }

    fn cell_xy(&self, col: u32, row: u32) -> (u32, u32) {
        (PADDING_X + col * CELL_W, BANNER_H + PADDING_Y + row * CELL_H)
    }

    fn draw_cursor(&self, visible: bool) {
        if !visible || !self.cursor_visible || !self.enabled {
            return;
        }
        let (x, y) = self.cell_xy(self.col, self.row);
        virtio_gpu::fill_rect(x, y + 8, CELL_W, 2, COLOR_CURSOR);
    }

    fn draw_banner(&self) {
        virtio_gpu::fill_rect(0, 0, self.width, BANNER_H, COLOR_BANNER_BG);
        let title = b" roket OS v0.1.0 | Hybrid Console (Linux ELF + Windows PE + macOS Mach-O)";
        for (i, &ch) in title.iter().enumerate() {
            let x = PADDING_X + (i as u32) * CELL_W;
            if x + CELL_W > self.width {
                break;
            }
            virtio_gpu::draw_glyph_8x8(x, 8, glyph_for(ch), COLOR_BANNER_FG, COLOR_BANNER_BG);
        }
    }

    fn clear_body(&mut self) {
        if self.enabled {
            virtio_gpu::fill_rect(0, BANNER_H, self.width, self.height - BANNER_H, COLOR_BG);
        }
        self.col = 0;
        self.row = 0;
        self.draw_cursor(true);
    }

    fn newline(&mut self) -> bool {
        self.col = 0;
        if self.row + 1 < self.rows {
            self.row += 1;
            false
        } else {
            let y_start = BANNER_H + PADDING_Y;
            let y_end = y_start + self.rows * CELL_H;
            if self.enabled {
                virtio_gpu::scroll_rows_up(y_start, y_end, CELL_H, COLOR_BG);
            }
            true
        }
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        // The VT state machine (incl. CPR/DA replies queued to the input)
        // must run even before the framebuffer console is activated:
        // headless boot tests drive a VT-only terminal. Drawing itself is
        // a no-op without geometry (see draw_cell/erase_* guards).
        if bytes.is_empty() {
            return;
        }
        self.draw_cursor(false);

        let mut dirty_min_y = self.height;
        let mut dirty_max_y = 0u32;
        let h = self.height;

        extend_dirty(&mut dirty_min_y, &mut dirty_max_y, h, self.row);

        for &b in bytes {
            // VT escape state machine (consumes ESC sequences; programs in
            // raw mode such as Edit speak VT, cooked shell output is plain).
            match self.vt {
                VtState::Esc => {
                    self.vt = match b {
                        b'[' => { self.csi_count = 0; self.csi_private = false; self.csi_cur = 0; self.csi_has_cur = false; VtState::Csi }
                        b']' => VtState::Osc,
                        b'P' | b'X' | b'^' | b'_' => VtState::Dcs,
                        b'7' => { self.saved_col = self.col; self.saved_row = self.row; VtState::Ground }
                        b'8' => { self.col = self.saved_col; self.row = self.saved_row; VtState::Ground }
                        b'D' => { self.row = self.row.saturating_add(1); self.clamp_cursor(); VtState::Ground }
                        b'E' => { self.row = self.row.saturating_add(1); self.col = 0; self.clamp_cursor(); VtState::Ground }
                        b'M' => { self.row = self.row.saturating_sub(1); VtState::Ground }
                        b'c' => { self.erase_all(); self.fg = COLOR_FG; self.bg = COLOR_BG; VtState::Ground }
                        _ => VtState::Ground,
                    };
                    continue;
                }
                VtState::Csi => {
                    if b == 0x1B {
                        self.vt = VtState::Esc;
                        self.csi_count = 0;
                        continue;
                    }
                    if (0x30..=0x3F).contains(&b) {
                        if b == b'?' {
                            self.csi_private = true;
                        } else if b == b';' {
                            if self.csi_count < 16 {
                                self.csi_params[self.csi_count as usize] = if self.csi_has_cur { self.csi_cur } else { 0 };
                                self.csi_count += 1;
                            }
                            self.csi_cur = 0;
                            self.csi_has_cur = false;
                        } else if b.is_ascii_digit() {
                            self.csi_cur = self.csi_cur.saturating_mul(10).saturating_add((b - b'0') as i32);
                            self.csi_has_cur = true;
                        }
                        // ':' and '<'..='?' intermediates are consumed silently.
                        continue;
                    }
                    if (0x20..=0x2F).contains(&b) {
                        continue; // intermediate bytes (e.g. space before q)
                    }
                    if (0x40..=0x7E).contains(&b) {
                        if self.csi_has_cur && self.csi_count < 16 {
                            self.csi_params[self.csi_count as usize] = self.csi_cur;
                            self.csi_count += 1;
                        }
                        self.handle_csi(b);
                        self.vt = VtState::Ground;
                        extend_dirty(&mut dirty_min_y, &mut dirty_max_y, h, self.row);
                        continue;
                    }
                    continue;
                }
                VtState::Osc => {
                    if b == 0x1B {
                        self.vt = VtState::OscEsc;
                    } else if b == 0x07 {
                        self.vt = VtState::Ground;
                    }
                    continue;
                }
                VtState::OscEsc => {
                    self.vt = if b == b'\\' { VtState::Ground } else { VtState::Esc };
                    continue;
                }
                VtState::Dcs => {
                    if b == 0x1B {
                        self.vt = VtState::Esc;
                    }
                    continue;
                }
                VtState::Ground => {}
            }
            if b == 0x1B {
                self.vt = VtState::Esc;
                continue;
            }
            match b {
                b'\r' => {
                    self.col = 0;
                }
                b'\n' => {
                    if self.newline() {
                        dirty_min_y = BANNER_H;
                        dirty_max_y = h;
                    } else {
                        extend_dirty(&mut dirty_min_y, &mut dirty_max_y, h, self.row);
                    }
                }
                0x08 | 0x7F => {
                    if self.col > 0 {
                        self.col -= 1;
                        let (x, y) = self.cell_xy(self.col, self.row);
                        virtio_gpu::fill_rect(x, y, CELL_W, CELL_H, self.bg);
                        extend_dirty(&mut dirty_min_y, &mut dirty_max_y, h, self.row);
                    }
                }
                0x0C => {
                    self.clear_body();
                    // clear_body reseeds colours: keep explicit current colours.
                    self.fg = COLOR_FG;
                    self.bg = COLOR_BG;
                    dirty_min_y = BANNER_H;
                    dirty_max_y = h;
                }
                b'\t' => {
                    let spaces = 8 - (self.col % 8);
                    for _ in 0..spaces {
                        if self.col >= self.cols {
                            if self.newline() {
                                dirty_min_y = BANNER_H;
                                dirty_max_y = h;
                            }
                            break;
                        }
                        let (x, y) = self.cell_xy(self.col, self.row);
                        virtio_gpu::fill_rect(x, y, CELL_W, CELL_H, self.bg);
                        self.col += 1;
                    }
                    extend_dirty(&mut dirty_min_y, &mut dirty_max_y, h, self.row);
                }
                0x20..=0x7E => {
                    self.draw_cell(b);
                    extend_dirty(&mut dirty_min_y, &mut dirty_max_y, h, self.row);
                }
                _ => {}
            }
        }

        extend_dirty(&mut dirty_min_y, &mut dirty_max_y, h, self.row);
        self.draw_cursor(true);

        if self.enabled && dirty_max_y > dirty_min_y {
            virtio_gpu::flush_lines(dirty_min_y, dirty_max_y - dirty_min_y);
        }
    }
}

fn extend_dirty(min_y: &mut u32, max_y: &mut u32, height: u32, row: u32) {
    let y0 = BANNER_H + PADDING_Y + row * CELL_H;
    let y1 = (y0 + CELL_H).min(height);
    if y0 < *min_y {
        *min_y = y0;
    }
    if y1 > *max_y {
        *max_y = y1;
    }
}

/// xterm ANSI 16-colour palette (0x00_RR_GG_BB).
static ANSI16: [u32; 16] = [
    0x00_00_00_00, 0x00_A8_00_00, 0x00_00_A8_00, 0x00_A8_54_00,
    0x00_00_00_A8, 0x00_A8_00_A8, 0x00_00_A8_A8, 0x00_A8_A8_A8,
    0x00_54_54_54, 0x00_FF_54_54, 0x00_54_FF_54, 0x00_FF_FF_54,
    0x00_54_54_FF, 0x00_FF_54_FF, 0x00_54_FF_FF, 0x00_FF_FF_FF,
];

fn color256(n: i32) -> u32 {
    match n {
        0..=15 => ANSI16[n as usize],
        16..=231 => {
            let v = n - 16;
            let levels = [0u32, 95, 135, 175, 215, 255];
            let r = levels[(v / 36) as usize];
            let g = levels[((v / 6) % 6) as usize];
            let b = levels[(v % 6) as usize];
            (r << 16) | (g << 8) | b
        }
        232..=255 => {
            let g = 8 + 10 * (n as u32 - 232);
            (g << 16) | (g << 8) | g
        }
        _ => COLOR_FG,
    }
}

fn format_csi_pos(row: u32, col: u32) -> alloc::vec::Vec<u8> {
    let mut out = alloc::vec::Vec::with_capacity(16);
    out.push(0x1B);
    out.push(b'[');
    let push_num = |out: &mut alloc::vec::Vec<u8>, mut n: u32| {
        if n == 0 {
            out.push(b'0');
            return;
        }
        let mut buf = [0u8; 10];
        let mut i = 0;
        while n > 0 {
            buf[i] = b'0' + (n % 10) as u8;
            n /= 10;
            i += 1;
        }
        for k in (0..i).rev() {
            out.push(buf[k]);
        }
    };
    push_num(&mut out, row);
    out.push(b';');
    push_num(&mut out, col);
    out.push(b'R');
    out
}

static CONSOLE: SpinLock<FbConsole> = SpinLock::new(FbConsole::new());

/// Activates the VirtIO-gpu framebuffer text console (clears screen and draws banner).
pub fn init() {
    let Some((w, h)) = virtio_gpu::dimensions() else {
        return;
    };
    if w < 160 || h < 80 {
        return;
    }
    let mut con = CONSOLE.lock_irqsave();
    con.width = w;
    con.height = h;
    con.cols = (w.saturating_sub(PADDING_X * 2)) / CELL_W;
    con.rows = (h.saturating_sub(BANNER_H + PADDING_Y * 2)) / CELL_H;
    con.enabled = true;
    con.draw_banner();
    con.clear_body();
    drop(con);
    virtio_gpu::flush_lines(0, h);
}

/// Cell geometry of the text console; falls back to 80x25 without a scanout.
pub fn size_cells() -> (u16, u16) {
    let con = CONSOLE.lock_irqsave();
    if con.enabled && con.cols > 0 && con.rows > 0 {
        return (con.cols.min(u16::MAX as u32) as u16, con.rows.min(u16::MAX as u32) as u16);
    }
    if let Some((w, h)) = virtio_gpu::dimensions() {
        if w >= 160 && h >= 80 {
            let cols = (w.saturating_sub(PADDING_X * 2)) / CELL_W;
            let rows = (h.saturating_sub(BANNER_H + PADDING_Y * 2)) / CELL_H;
            if cols > 0 && rows > 0 {
                return (cols.min(u16::MAX as u32) as u16, rows.min(u16::MAX as u32) as u16);
            }
        }
    }
    (80, 25)
}

/// Writes UTF-8/ASCII bytes to the framebuffer console if enabled.
pub fn write_bytes(bytes: &[u8]) {
    let mut con = CONSOLE.lock_irqsave();
    con.write_bytes(bytes);
}

fn glyph_for(ch: u8) -> &'static [u8; 8] {
    if (0x20..=0x7E).contains(&ch) {
        &FONT_8X8[(ch - 0x20) as usize]
    } else {
        &FONT_8X8[(b'?' - 0x20) as usize]
    }
}

// Public-domain 8x8 ASCII bitmap font (0x20..=0x7E), MSB-first per row.
static FONT_8X8: [[u8; 8]; 95] = [
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // ' '
    [0x18, 0x3C, 0x3C, 0x18, 0x18, 0x00, 0x18, 0x00], // '!'
    [0x36, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // '"'
    [0x36, 0x36, 0x7F, 0x36, 0x7F, 0x36, 0x36, 0x00], // '#'
    [0x0C, 0x3E, 0x03, 0x1E, 0x30, 0x1F, 0x0C, 0x00], // '$'
    [0x00, 0x63, 0x33, 0x18, 0x0C, 0x66, 0x63, 0x00], // '%'
    [0x1C, 0x36, 0x1C, 0x6E, 0x3B, 0x33, 0x6E, 0x00], // '&'
    [0x06, 0x06, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00], // '\''
    [0x18, 0x0C, 0x06, 0x06, 0x06, 0x0C, 0x18, 0x00], // '('
    [0x06, 0x0C, 0x18, 0x18, 0x18, 0x0C, 0x06, 0x00], // ')'
    [0x00, 0x66, 0x3C, 0xFF, 0x3C, 0x66, 0x00, 0x00], // '*'
    [0x00, 0x0C, 0x0C, 0x3F, 0x0C, 0x0C, 0x00, 0x00], // '+'
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C, 0x06], // ','
    [0x00, 0x00, 0x00, 0x3F, 0x00, 0x00, 0x00, 0x00], // '-'
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C, 0x00], // '.'
    [0x60, 0x30, 0x18, 0x0C, 0x06, 0x03, 0x01, 0x00], // '/'
    [0x3E, 0x63, 0x73, 0x7B, 0x6F, 0x67, 0x3E, 0x00], // '0'
    [0x0C, 0x0E, 0x0C, 0x0C, 0x0C, 0x0C, 0x3F, 0x00], // '1'
    [0x1E, 0x33, 0x30, 0x1C, 0x06, 0x33, 0x3F, 0x00], // '2'
    [0x1E, 0x33, 0x30, 0x1C, 0x30, 0x33, 0x1E, 0x00], // '3'
    [0x38, 0x3C, 0x36, 0x33, 0x7F, 0x30, 0x78, 0x00], // '4'
    [0x3F, 0x03, 0x1F, 0x30, 0x30, 0x33, 0x1E, 0x00], // '5'
    [0x1C, 0x06, 0x03, 0x1F, 0x33, 0x33, 0x1E, 0x00], // '6'
    [0x3F, 0x33, 0x30, 0x18, 0x0C, 0x0C, 0x0C, 0x00], // '7'
    [0x1E, 0x33, 0x33, 0x1E, 0x33, 0x33, 0x1E, 0x00], // '8'
    [0x1E, 0x33, 0x33, 0x3E, 0x30, 0x18, 0x0E, 0x00], // '9'
    [0x00, 0x0C, 0x0C, 0x00, 0x00, 0x0C, 0x0C, 0x00], // ':'
    [0x00, 0x0C, 0x0C, 0x00, 0x00, 0x0C, 0x0C, 0x06], // ';'
    [0x18, 0x0C, 0x06, 0x03, 0x06, 0x0C, 0x18, 0x00], // '<'
    [0x00, 0x00, 0x3F, 0x00, 0x00, 0x3F, 0x00, 0x00], // '='
    [0x06, 0x0C, 0x18, 0x30, 0x18, 0x0C, 0x06, 0x00], // '>'
    [0x1E, 0x33, 0x30, 0x18, 0x0C, 0x00, 0x0C, 0x00], // '?'
    [0x3E, 0x63, 0x7B, 0x7B, 0x7B, 0x03, 0x1E, 0x00], // '@'
    [0x0C, 0x1E, 0x33, 0x33, 0x3F, 0x33, 0x33, 0x00], // 'A'
    [0x3F, 0x66, 0x66, 0x3E, 0x66, 0x66, 0x3F, 0x00], // 'B'
    [0x3C, 0x66, 0x03, 0x03, 0x03, 0x66, 0x3C, 0x00], // 'C'
    [0x1F, 0x36, 0x66, 0x66, 0x66, 0x36, 0x1F, 0x00], // 'D'
    [0x7F, 0x46, 0x16, 0x1E, 0x16, 0x46, 0x7F, 0x00], // 'E'
    [0x7F, 0x46, 0x16, 0x1E, 0x16, 0x06, 0x0F, 0x00], // 'F'
    [0x3C, 0x66, 0x03, 0x03, 0x73, 0x66, 0x7C, 0x00], // 'G'
    [0x33, 0x33, 0x33, 0x3F, 0x33, 0x33, 0x33, 0x00], // 'H'
    [0x1E, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x1E, 0x00], // 'I'
    [0x78, 0x30, 0x30, 0x30, 0x33, 0x33, 0x1E, 0x00], // 'J'
    [0x67, 0x66, 0x36, 0x1E, 0x36, 0x66, 0x67, 0x00], // 'K'
    [0x0F, 0x06, 0x06, 0x06, 0x46, 0x66, 0x7F, 0x00], // 'L'
    [0x63, 0x77, 0x7F, 0x7F, 0x6B, 0x63, 0x63, 0x00], // 'M'
    [0x63, 0x67, 0x6F, 0x7B, 0x73, 0x63, 0x63, 0x00], // 'N'
    [0x1C, 0x36, 0x63, 0x63, 0x63, 0x36, 0x1C, 0x00], // 'O'
    [0x3F, 0x66, 0x66, 0x3E, 0x06, 0x06, 0x0F, 0x00], // 'P'
    [0x1E, 0x33, 0x33, 0x33, 0x3B, 0x1E, 0x38, 0x00], // 'Q'
    [0x3F, 0x66, 0x66, 0x3E, 0x36, 0x66, 0x67, 0x00], // 'R'
    [0x1E, 0x33, 0x07, 0x0E, 0x38, 0x33, 0x1E, 0x00], // 'S'
    [0x3F, 0x2D, 0x0C, 0x0C, 0x0C, 0x0C, 0x1E, 0x00], // 'T'
    [0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x3F, 0x00], // 'U'
    [0x33, 0x33, 0x33, 0x33, 0x33, 0x1E, 0x0C, 0x00], // 'V'
    [0x63, 0x63, 0x63, 0x6B, 0x7F, 0x77, 0x63, 0x00], // 'W'
    [0x63, 0x63, 0x36, 0x1C, 0x1C, 0x36, 0x63, 0x00], // 'X'
    [0x33, 0x33, 0x33, 0x1E, 0x0C, 0x0C, 0x1E, 0x00], // 'Y'
    [0x7F, 0x63, 0x31, 0x18, 0x4C, 0x66, 0x7F, 0x00], // 'Z'
    [0x1E, 0x06, 0x06, 0x06, 0x06, 0x06, 0x1E, 0x00], // '['
    [0x03, 0x06, 0x0C, 0x18, 0x30, 0x60, 0x40, 0x00], // '\\'
    [0x1E, 0x18, 0x18, 0x18, 0x18, 0x18, 0x1E, 0x00], // ']'
    [0x08, 0x1C, 0x36, 0x63, 0x00, 0x00, 0x00, 0x00], // '^'
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF], // '_'
    [0x0C, 0x0C, 0x18, 0x00, 0x00, 0x00, 0x00, 0x00], // '`'
    [0x00, 0x00, 0x1E, 0x30, 0x3E, 0x33, 0x6E, 0x00], // 'a'
    [0x07, 0x06, 0x06, 0x3E, 0x66, 0x66, 0x3B, 0x00], // 'b'
    [0x00, 0x00, 0x1E, 0x33, 0x03, 0x33, 0x1E, 0x00], // 'c'
    [0x38, 0x30, 0x30, 0x3E, 0x33, 0x33, 0x6E, 0x00], // 'd'
    [0x00, 0x00, 0x1E, 0x33, 0x3F, 0x03, 0x1E, 0x00], // 'e'
    [0x1C, 0x36, 0x06, 0x0F, 0x06, 0x06, 0x0F, 0x00], // 'f'
    [0x00, 0x00, 0x6E, 0x33, 0x33, 0x3E, 0x30, 0x1F], // 'g'
    [0x07, 0x06, 0x36, 0x6E, 0x66, 0x66, 0x67, 0x00], // 'h'
    [0x0C, 0x00, 0x0E, 0x0C, 0x0C, 0x0C, 0x1E, 0x00], // 'i'
    [0x30, 0x00, 0x30, 0x30, 0x30, 0x33, 0x33, 0x1E], // 'j'
    [0x07, 0x06, 0x66, 0x36, 0x1E, 0x36, 0x67, 0x00], // 'k'
    [0x0E, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x1E, 0x00], // 'l'
    [0x00, 0x00, 0x33, 0x7F, 0x7F, 0x6B, 0x63, 0x00], // 'm'
    [0x00, 0x00, 0x1F, 0x33, 0x33, 0x33, 0x33, 0x00], // 'n'
    [0x00, 0x00, 0x1E, 0x33, 0x33, 0x33, 0x1E, 0x00], // 'o'
    [0x00, 0x00, 0x3B, 0x66, 0x66, 0x3E, 0x06, 0x0F], // 'p'
    [0x00, 0x00, 0x6E, 0x33, 0x33, 0x3E, 0x30, 0x78], // 'q'
    [0x00, 0x00, 0x3B, 0x6E, 0x66, 0x06, 0x0F, 0x00], // 'r'
    [0x00, 0x00, 0x3E, 0x03, 0x1E, 0x30, 0x1F, 0x00], // 's'
    [0x08, 0x0C, 0x3E, 0x0C, 0x0C, 0x2C, 0x18, 0x00], // 't'
    [0x00, 0x00, 0x33, 0x33, 0x33, 0x33, 0x6E, 0x00], // 'u'
    [0x00, 0x00, 0x33, 0x33, 0x33, 0x1E, 0x0C, 0x00], // 'v'
    [0x00, 0x00, 0x63, 0x6B, 0x7F, 0x7F, 0x36, 0x00], // 'w'
    [0x00, 0x00, 0x63, 0x36, 0x1C, 0x36, 0x63, 0x00], // 'x'
    [0x00, 0x00, 0x33, 0x33, 0x33, 0x3E, 0x30, 0x1F], // 'y'
    [0x00, 0x00, 0x3F, 0x19, 0x0C, 0x26, 0x3F, 0x00], // 'z'
    [0x38, 0x0C, 0x0C, 0x07, 0x0C, 0x0C, 0x38, 0x00], // '{'
    [0x18, 0x18, 0x18, 0x00, 0x18, 0x18, 0x18, 0x00], // '|'
    [0x07, 0x0C, 0x0C, 0x38, 0x0C, 0x0C, 0x07, 0x00], // '}'
    [0x6E, 0x3B, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // '~'
];
