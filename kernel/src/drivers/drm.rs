use alloc::vec::Vec;
use core::ptr;

use crate::drivers::virtio_gpu;
use crate::error::KernelError;
use crate::mm::{self, PAGE_SIZE, PhysAddr, frame};
use crate::object::{KernelObject, ObjectKind};
use crate::sync::spinlock::SpinLock;

const MAX_DUMB_BUFFERS: usize = 8;

/// Offset slot stride used to encode a dumb-buffer handle into `mmap` offset.
pub const DUMB_MAP_SHIFT: u32 = 24; // 16 MiB slot per handle

struct DumbBuffer {
    handle: u32,
    frames: Vec<PhysAddr>,
}

struct FbEntry {
    fb_id: u32,
    handle: u32,
    width: u32,
    height: u32,
    pitch: u32,
}

struct DrmState {
    next_handle: u32,
    next_fb_id: u32,
    active_fb: u32,
    buffers: Vec<DumbBuffer>,
    fbs: Vec<FbEntry>,
}

static DRM_STATE: SpinLock<DrmState> = SpinLock::new(DrmState {
    next_handle: 1,
    next_fb_id: 1,
    active_fb: 0,
    buffers: Vec::new(),
    fbs: Vec::new(),
});

/// Returns the active scanout `(width, height)` if `virtio-gpu` is initialized.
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
    let page_count = ((size as usize).checked_add(PAGE_SIZE - 1).ok_or(KernelError::OutOfMemory)?) / PAGE_SIZE;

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
    st.buffers.push(DumbBuffer {
        handle,
        frames,
    });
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
pub fn add_fb(handle: u32, width: u32, height: u32, pitch: u32) -> Result<u32, KernelError> {
    let mut st = DRM_STATE.lock_irqsave();
    if !st.buffers.iter().any(|b| b.handle == handle) {
        return Err(KernelError::NotFound);
    }
    let fb_id = st.next_fb_id;
    st.next_fb_id = st.next_fb_id.saturating_add(1).max(1);
    st.fbs.push(FbEntry {
        fb_id,
        handle,
        width,
        height,
        pitch,
    });
    Ok(fb_id)
}

/// Returns the currently active `fb_id`.
pub fn active_fb_id() -> u32 {
    DRM_STATE.lock_irqsave().active_fb
}

/// Copies the specified framebuffer's dumb buffer onto the `virtio-gpu` scanout and flushes it.
pub fn present_fb(fb_id: u32) -> Result<(), KernelError> {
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

    let mut row = Vec::new();
    let row_bytes = (copy_w as usize) * 4;
    row.resize(row_bytes, 0u8);
    let dst_stride = (dst_w as usize) * 4;

    for y in 0..copy_h {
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
    virtio_gpu::flush_all()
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
    let removed_active = st.fbs.iter().any(|f| f.handle == handle && f.fb_id == st.active_fb);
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

/// Neutral display controller node exposed at `/dev/dri/card0`.
pub struct DrmCardObject;

impl KernelObject for DrmCardObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::File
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
}
