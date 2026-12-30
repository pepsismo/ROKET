use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::ptr;

use crate::drivers::virtio_gpu;
use crate::error::KernelError;
use crate::mm::{self, PAGE_SIZE, PhysAddr, frame};
use crate::object::{KernelObject, ObjectKind};
use crate::sync::spinlock::SpinLock;

const MAX_DUMB_BUFFERS: usize = 32;
const MAX_PROP_BLOBS: usize = 32;
const MAX_PROP_BLOB_BYTES: usize = 65536;
const MAX_CARD_EVENTS: usize = 64;

/// Size in bytes of an opaque DRM event packet queued on a card object.
pub const DRM_EVENT_BYTES: usize = 32;

/// Offset slot stride used to encode a dumb-buffer handle into `mmap` offset.
pub const DUMB_MAP_SHIFT: u32 = 24; // 16 MiB slot per handle

/// Neutral framebuffer metadata stored by the display controller.
#[derive(Debug, Clone, Copy)]
pub struct FbInfo {
    pub fb_id: u32,
    pub handle: u32,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
    pub bpp: u32,
    pub depth: u32,
    pub pixel_format: u32,
}

struct DumbBuffer {
    handle: u32,
    frames: Vec<PhysAddr>,
}

struct DrmState {
    next_handle: u32,
    next_fb_id: u32,
    active_fb: u32,
    crtc_active: bool,
    mode_blob_id: u32,
    next_blob_id: u32,
    next_card_id: u64,
    master_card_id: Option<u64>,
    vblank_seq: u32,
    buffers: Vec<DumbBuffer>,
    fbs: Vec<FbInfo>,
    blobs: Vec<(u32, Vec<u8>)>,
}

static DRM_STATE: SpinLock<DrmState> = SpinLock::new(DrmState {
    next_handle: 1,
    next_fb_id: 1,
    active_fb: 0,
    crtc_active: true,
    mode_blob_id: 0,
    next_blob_id: 100,
    next_card_id: 1,
    master_card_id: None,
    vblank_seq: 0,
    buffers: Vec::new(),
    fbs: Vec::new(),
    blobs: Vec::new(),
});

/// Returns the active scanout `(width, height)` if `virtio-gpu` or GOP fb is initialized.
pub fn dimensions() -> Option<(u32, u32)> {
    virtio_gpu::dimensions()
}

/// Creates a zeroed dumb buffer backed by physical 4 KiB frames.
/// Returns `(handle, pitch, size_bytes)`.
pub fn create_dumb(width: u32, height: u32, bpp: u32) -> Result<(u32, u32, u64), KernelError> {
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err(KernelError::InvalidArgument);
    }
    let bytes_pp = (bpp.max(8) + 7) / 8;
    let pitch = width
        .checked_mul(bytes_pp)
        .ok_or(KernelError::InvalidArgument)?;
    let size = (pitch as u64)
        .checked_mul(height as u64)
        .ok_or(KernelError::InvalidArgument)?;
    let page_count = ((size as usize)
        .checked_add(PAGE_SIZE - 1)
        .ok_or(KernelError::OutOfMemory)?)
        / PAGE_SIZE;

    let mut st = DRM_STATE.lock_irqsave();
    if st.buffers.len() >= MAX_DUMB_BUFFERS {
        return Err(KernelError::OutOfMemory);
    }

    let mut frames = Vec::with_capacity(page_count);
    for _ in 0..page_count {
        let phys = match frame::alloc_frame() {
            Ok(p) => p,
            Err(_) => {
                for f in frames.drain(..) {
                    let _ = frame::dealloc_frame(f);
                }
                return Err(KernelError::OutOfMemory);
            }
        };
        let hhdm = mm::phys_to_virt(phys)?;
        // SAFETY: Newly allocated 4 KiB frame mapped via HHDM; zeroing before exposing to userland.
        unsafe {
            ptr::write_bytes(hhdm.as_mut_ptr::<u8>(), 0, PAGE_SIZE);
        }
        frames.push(phys);
    }

    let handle = st.next_handle;
    st.next_handle = st.next_handle.saturating_add(1).max(1);
    st.buffers.push(DumbBuffer { handle, frames });
    Ok((handle, pitch, (page_count * PAGE_SIZE) as u64))
}

/// Returns the fake `mmap` byte offset for a dumb-buffer handle.
pub fn map_dumb_offset(handle: u32) -> Result<u64, KernelError> {
    let st = DRM_STATE.lock_irqsave();
    if st.buffers.iter().any(|b| b.handle == handle) {
        Ok(u64::from(handle) << DUMB_MAP_SHIFT)
    } else {
        Err(KernelError::NotFound)
    }
}

/// Registers a framebuffer ID referencing an existing dumb buffer.
pub fn add_fb(
    handle: u32,
    width: u32,
    height: u32,
    pitch: u32,
    bpp: u32,
    depth: u32,
    pixel_format: u32,
) -> Result<u32, KernelError> {
    let mut st = DRM_STATE.lock_irqsave();
    if !st.buffers.iter().any(|b| b.handle == handle) {
        return Err(KernelError::NotFound);
    }
    let fb_id = st.next_fb_id;
    st.next_fb_id = st.next_fb_id.saturating_add(1).max(1);
    st.fbs.push(FbInfo {
        fb_id,
        handle,
        width,
        height,
        pitch,
        bpp,
        depth,
        pixel_format,
    });
    Ok(fb_id)
}

/// Lists registered framebuffer IDs into `out`, returning the total count available.
pub fn list_fbs(out: &mut [u32]) -> usize {
    let st = DRM_STATE.lock_irqsave();
    for (slot, fb) in out.iter_mut().zip(st.fbs.iter()) {
        *slot = fb.fb_id;
    }
    st.fbs.len()
}

/// Queries metadata for a registered framebuffer ID.
pub fn get_fb(fb_id: u32) -> Result<FbInfo, KernelError> {
    let st = DRM_STATE.lock_irqsave();
    st.fbs
        .iter()
        .copied()
        .find(|f| f.fb_id == fb_id)
        .ok_or(KernelError::NotFound)
}

/// Removes a framebuffer ID without freeing the underlying dumb buffer.
pub fn rm_fb(fb_id: u32) -> Result<(), KernelError> {
    let mut st = DRM_STATE.lock_irqsave();
    let idx = st
        .fbs
        .iter()
        .position(|f| f.fb_id == fb_id)
        .ok_or(KernelError::NotFound)?;
    st.fbs.remove(idx);
    if st.active_fb == fb_id {
        st.active_fb = 0;
    }
    Ok(())
}

/// Returns the currently active `fb_id`.
pub fn active_fb_id() -> u32 {
    DRM_STATE.lock_irqsave().active_fb
}

/// Returns `(active_fb, crtc_active, mode_blob_id)`.
pub fn crtc_state() -> (u32, bool, u32) {
    let st = DRM_STATE.lock_irqsave();
    (st.active_fb, st.crtc_active, st.mode_blob_id)
}

/// Updates neutral CRTC active/mode-blob state.
pub fn set_crtc_state(active: Option<bool>, mode_blob_id: Option<u32>) {
    let mut st = DRM_STATE.lock_irqsave();
    if let Some(a) = active {
        st.crtc_active = a;
    }
    if let Some(id) = mode_blob_id {
        st.mode_blob_id = id;
    }
}

/// Stores an opaque property blob and returns its ID (`100+`).
pub fn create_blob(data: &[u8]) -> Result<u32, KernelError> {
    if data.len() > MAX_PROP_BLOB_BYTES {
        return Err(KernelError::InvalidArgument);
    }
    let mut st = DRM_STATE.lock_irqsave();
    if st.blobs.len() >= MAX_PROP_BLOBS {
        return Err(KernelError::OutOfMemory);
    }
    let id = st.next_blob_id;
    st.next_blob_id = st.next_blob_id.saturating_add(1).max(100);
    st.blobs.push((id, data.to_vec()));
    Ok(id)
}

/// Retrieves a copy of an opaque property blob by ID.
pub fn get_blob(blob_id: u32) -> Result<Vec<u8>, KernelError> {
    let st = DRM_STATE.lock_irqsave();
    st.blobs
        .iter()
        .find(|(id, _)| *id == blob_id)
        .map(|(_, data)| data.clone())
        .ok_or(KernelError::NotFound)
}

/// Deletes an opaque property blob by ID.
pub fn destroy_blob(blob_id: u32) -> Result<(), KernelError> {
    let mut st = DRM_STATE.lock_irqsave();
    let idx = st
        .blobs
        .iter()
        .position(|(id, _)| *id == blob_id)
        .ok_or(KernelError::NotFound)?;
    st.blobs.remove(idx);
    if st.mode_blob_id == blob_id {
        st.mode_blob_id = 0;
    }
    Ok(())
}

/// Returns `(sequence, tv_sec, tv_usec)` using the monotonic 10 ms timer tick (~60 Hz vblank).
pub fn vblank_status(advance: bool) -> (u32, u32, u32) {
    let ticks = crate::arch::x86_64::idt::timer_ticks();
    let total_us = ticks.saturating_mul(10_000);
    let tv_sec = (total_us / 1_000_000) as u32;
    let tv_usec = (total_us % 1_000_000) as u32;
    let hw_seq = (ticks.saturating_mul(60) / 100) as u32;

    let mut st = DRM_STATE.lock_irqsave();
    let seq = if advance {
        let next = if hw_seq > st.vblank_seq {
            hw_seq
        } else {
            st.vblank_seq.wrapping_add(1)
        };
        st.vblank_seq = next;
        next
    } else {
        if hw_seq > st.vblank_seq {
            st.vblank_seq = hw_seq;
        }
        st.vblank_seq
    };
    (seq, tv_sec, tv_usec)
}

fn present_fb_rows(fb_id: u32, y_start: u32, y_end: u32, full_flush: bool) -> Result<(), KernelError> {
    let Some((dst_w, dst_h)) = virtio_gpu::dimensions() else {
        return Err(KernelError::NotFound);
    };
    if fb_id == 0 {
        DRM_STATE.lock_irqsave().active_fb = 0;
        return Ok(());
    }

    let (src_frames, copy_w, copy_h, src_pitch) = {
        let mut st = DRM_STATE.lock_irqsave();
        let fb = st
            .fbs
            .iter()
            .find(|f| f.fb_id == fb_id)
            .ok_or(KernelError::NotFound)?;
        let handle = fb.handle;
        let w = fb.width.min(dst_w);
        let h = fb.height.min(dst_h);
        let pitch = fb.pitch;
        let cloned = st
            .buffers
            .iter()
            .find(|b| b.handle == handle)
            .ok_or(KernelError::NotFound)?
            .frames
            .clone();
        st.active_fb = fb_id;
        (cloned, w, h, pitch)
    };

    let y0 = y_start.min(copy_h);
    let y1 = y_end.min(copy_h);
    if y0 >= y1 {
        return Ok(());
    }

    let mut row = Vec::new();
    let row_bytes = (copy_w as usize) * 4;
    row.resize(row_bytes, 0u8);
    let dst_stride = (dst_w as usize) * 4;

    for y in y0..y1 {
        let src_row_off = (y as usize) * (src_pitch as usize);
        let mut copied = 0usize;
        while copied < row_bytes {
            let abs = src_row_off + copied;
            let fi = abs / PAGE_SIZE;
            let ip = abs % PAGE_SIZE;
            if fi >= src_frames.len() {
                break;
            }
            let chunk = (row_bytes - copied).min(PAGE_SIZE - ip);
            let hhdm = mm::phys_to_virt(src_frames[fi])?;
            // SAFETY: `ip + chunk <= PAGE_SIZE` inside an owned 4 KiB frame.
            unsafe {
                ptr::copy_nonoverlapping(
                    hhdm.as_ptr::<u8>().add(ip),
                    row.as_mut_ptr().add(copied),
                    chunk,
                );
            }
            copied += chunk;
        }
        let _ = virtio_gpu::write_pixels_at((y as usize) * dst_stride, &row);
    }
    if full_flush {
        virtio_gpu::flush_all()
    } else {
        virtio_gpu::flush_lines(y0, y1 - y0);
        Ok(())
    }
}

/// Copies the specified framebuffer's dumb buffer onto the scanout and flushes it.
pub fn present_fb(fb_id: u32) -> Result<(), KernelError> {
    present_fb_rows(fb_id, 0, u32::MAX, true)
}

/// Flushes damaged regions `(x1, y1, x2, y2)` of `fb_id` onto the scanout.
pub fn dirty_fb(fb_id: u32, clips: &[(u16, u16, u16, u16)]) -> Result<(), KernelError> {
    if clips.is_empty() {
        return present_fb(fb_id);
    }
    let mut min_y = u32::MAX;
    let mut max_y = 0u32;
    for &(_, y1, _, y2) in clips {
        let ya = u32::from(y1);
        let yb = u32::from(y2);
        if ya < yb {
            if ya < min_y {
                min_y = ya;
            }
            if yb > max_y {
                max_y = yb;
            }
        }
    }
    if min_y >= max_y {
        return present_fb(fb_id);
    }
    present_fb_rows(fb_id, min_y, max_y, false)
}

/// Releases a dumb buffer and any `fb_id` entries referencing it.
pub fn destroy_dumb(handle: u32) -> Result<(), KernelError> {
    let mut st = DRM_STATE.lock_irqsave();
    let idx = st
        .buffers
        .iter()
        .position(|b| b.handle == handle)
        .ok_or(KernelError::NotFound)?;
    let buf = st.buffers.remove(idx);
    let removed_active = st
        .fbs
        .iter()
        .any(|f| f.handle == handle && f.fb_id == st.active_fb);
    st.fbs.retain(|f| f.handle != handle);
    if removed_active {
        st.active_fb = 0;
    }
    drop(st);
    for phys in buf.frames {
        let _ = frame::dealloc_frame(phys);
    }
    Ok(())
}

/// Neutral per-open-FD display controller node exposed at `/dev/dri/card0`.
pub struct DrmCardObject {
    card_id: u64,
    events: SpinLock<VecDeque<[u8; DRM_EVENT_BYTES]>>,
}

impl DrmCardObject {
    pub fn new() -> Self {
        let mut st = DRM_STATE.lock_irqsave();
        let card_id = st.next_card_id;
        st.next_card_id = st.next_card_id.saturating_add(1).max(1);
        if st.master_card_id.is_none() {
            st.master_card_id = Some(card_id);
        }
        Self {
            card_id,
            events: SpinLock::new(VecDeque::new()),
        }
    }

    pub fn set_master(&self) -> Result<(), KernelError> {
        let mut st = DRM_STATE.lock_irqsave();
        match st.master_card_id {
            None => {
                st.master_card_id = Some(self.card_id);
                Ok(())
            }
            Some(id) if id == self.card_id => Ok(()),
            Some(_) => Err(KernelError::PermissionDenied),
        }
    }

    pub fn drop_master(&self) -> Result<(), KernelError> {
        let mut st = DRM_STATE.lock_irqsave();
        if st.master_card_id == Some(self.card_id) {
            st.master_card_id = None;
        }
        Ok(())
    }

    pub fn enqueue_event(&self, ev: [u8; DRM_EVENT_BYTES]) {
        let mut q = self.events.lock_irqsave();
        if q.len() >= MAX_CARD_EVENTS {
            q.pop_front();
        }
        q.push_back(ev);
    }
}

impl Default for DrmCardObject {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for DrmCardObject {
    fn drop(&mut self) {
        let mut st = DRM_STATE.lock_irqsave();
        if st.master_card_id == Some(self.card_id) {
            st.master_card_id = None;
        }
    }
}

impl KernelObject for DrmCardObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::File
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        self.read_with_mode(buf, false)
    }

    fn read_with_mode(&self, buf: &mut [u8], _nonblock: bool) -> Result<usize, KernelError> {
        if buf.len() < DRM_EVENT_BYTES {
            return Err(KernelError::InvalidArgument);
        }
        let mut q = self.events.lock_irqsave();
        if q.is_empty() {
            return Err(KernelError::WouldBlock);
        }
        let mut written = 0usize;
        while written + DRM_EVENT_BYTES <= buf.len() {
            let Some(ev) = q.pop_front() else {
                break;
            };
            buf[written..written + DRM_EVENT_BYTES].copy_from_slice(&ev);
            written += DRM_EVENT_BYTES;
        }
        Ok(written)
    }

    fn poll_status(&self) -> (bool, bool) {
        (!self.events.lock_irqsave().is_empty(), true)
    }

    fn device_frames(&self, page_offset: usize, page_count: usize) -> Option<Vec<PhysAddr>> {
        if page_count == 0 {
            return None;
        }
        let byte_off = (page_offset as u64).checked_mul(PAGE_SIZE as u64)?;
        let handle = (byte_off >> DUMB_MAP_SHIFT) as u32;
        let inner_off = (byte_off & ((1u64 << DUMB_MAP_SHIFT) - 1)) as usize;
        let inner_page = inner_off / PAGE_SIZE;
        let st = DRM_STATE.lock_irqsave();
        let buf = st.buffers.iter().find(|b| b.handle == handle)?;
        let end = inner_page.checked_add(page_count)?;
        if end > buf.frames.len() {
            return None;
        }
        Some(buf.frames[inner_page..end].to_vec())
    }

    fn sync_device(&self) -> Result<(), KernelError> {
        let fb = active_fb_id();
        if fb != 0 {
            present_fb(fb)?;
        }
        Ok(())
    }

    fn is_writable_file(&self) -> bool {
        true
    }

    fn is_drm_card(&self) -> bool {
        true
    }

    fn as_drm_card(&self) -> Option<&DrmCardObject> {
        Some(self)
    }
}
