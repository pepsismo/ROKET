use alloc::vec::Vec;
use core::mem::{offset_of, size_of};
use core::ptr;
use core::sync::atomic::{AtomicU64, Ordering, fence};

use crate::drivers::pci::{self, PciAddress};
use crate::error::KernelError;
use crate::mm::paging::{self, PageFlags};
use crate::mm::{PAGE_MASK, PAGE_SIZE, PhysAddr, VirtAddr, frame, phys_to_virt};
use crate::sync::spinlock::SpinLock;

const VIRTIO_VENDOR_ID: u16 = 0x1AF4;
const VIRTIO_GPU_DEVICE_IDS: [u16; 1] = [0x1050];

const PCI_CAP_ID_VENDOR: u8 = 0x09;
const VIRTIO_PCI_CAP_COMMON_CFG: u8 = 1;
const VIRTIO_PCI_CAP_NOTIFY_CFG: u8 = 2;

const STATUS_ACKNOWLEDGE: u8 = 1;
const STATUS_DRIVER: u8 = 2;
const STATUS_DRIVER_OK: u8 = 4;
const STATUS_FEATURES_OK: u8 = 8;

const VIRTQ_DESC_F_NEXT: u16 = 1;
const VIRTQ_DESC_F_WRITE: u16 = 2;
const QUEUE_SIZE: usize = 16;

// VirtIO GPU 2D command & response codes (VirtIO Spec 1.2, Section 5.7.6.7)
const VIRTIO_GPU_CMD_GET_DISPLAY_INFO: u32 = 0x0100;
const VIRTIO_GPU_CMD_RESOURCE_CREATE_2D: u32 = 0x0101;
const VIRTIO_GPU_CMD_SET_SCANOUT: u32 = 0x0103;
const VIRTIO_GPU_CMD_RESOURCE_FLUSH: u32 = 0x0104;
const VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D: u32 = 0x0105;
const VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING: u32 = 0x0106;

const VIRTIO_GPU_RESP_OK_NODATA: u32 = 0x1100;
const VIRTIO_GPU_RESP_OK_DISPLAY_INFO: u32 = 0x1101;

const VIRTIO_GPU_FORMAT_B8G8R8X8_UNORM: u32 = 2;
const RESOURCE_ID: u32 = 1;

const VIRTIO_GPU_MMIO_BASE: u64 = 0xFFFF_A200_0000_0000;
static NEXT_GPU_MMIO_VIRT: AtomicU64 = AtomicU64::new(VIRTIO_GPU_MMIO_BASE);

#[repr(C)]
struct VirtioPciCommonCfg {
    device_feature_select: u32,
    device_feature: u32,
    driver_feature_select: u32,
    driver_feature: u32,
    msix_config: u16,
    num_queues: u16,
    device_status: u8,
    config_generation: u8,
    queue_select: u16,
    queue_size: u16,
    queue_msix_vector: u16,
    queue_enable: u16,
    queue_notify_off: u16,
    queue_desc: u64,
    queue_driver: u64,
    queue_device: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VirtqDesc {
    addr: u64,
    len: u32,
    flags: u16,
    next: u16,
}

#[repr(C)]
struct VirtqAvail {
    flags: u16,
    idx: u16,
    ring: [u16; QUEUE_SIZE],
    used_event: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VirtqUsedElem {
    id: u32,
    len: u32,
}

#[repr(C)]
struct VirtqUsed {
    flags: u16,
    idx: u16,
    ring: [VirtqUsedElem; QUEUE_SIZE],
    avail_event: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VirtioGpuCtrlHdr {
    hdr_type: u32,
    flags: u32,
    fence_id: u64,
    ctx_id: u32,
    ring_idx: u8,
    padding: [u8; 3],
}

impl VirtioGpuCtrlHdr {
    const fn new(hdr_type: u32) -> Self {
        Self {
            hdr_type,
            flags: 0,
            fence_id: 0,
            ctx_id: 0,
            ring_idx: 0,
            padding: [0; 3],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VirtioGpuRect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VirtioGpuDisplayOne {
    r: VirtioGpuRect,
    enabled: u32,
    flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VirtioGpuRespDisplayInfo {
    hdr: VirtioGpuCtrlHdr,
    pmodes: [VirtioGpuDisplayOne; 16],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VirtioGpuResourceCreate2d {
    hdr: VirtioGpuCtrlHdr,
    resource_id: u32,
    format: u32,
    width: u32,
    height: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VirtioGpuResourceAttachBacking {
    hdr: VirtioGpuCtrlHdr,
    resource_id: u32,
    nr_entries: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VirtioGpuMemEntry {
    addr: u64,
    length: u32,
    padding: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VirtioGpuSetScanout {
    hdr: VirtioGpuCtrlHdr,
    r: VirtioGpuRect,
    scanout_id: u32,
    resource_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VirtioGpuTransferToHost2d {
    hdr: VirtioGpuCtrlHdr,
    r: VirtioGpuRect,
    offset: u64,
    resource_id: u32,
    padding: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VirtioGpuResourceFlush {
    hdr: VirtioGpuCtrlHdr,
    r: VirtioGpuRect,
    resource_id: u32,
    padding: u32,
}

const _: () = assert!(size_of::<VirtioGpuCtrlHdr>() == 24);
const _: () = assert!(size_of::<VirtioGpuRect>() == 16);
const _: () = assert!(size_of::<VirtioGpuDisplayOne>() == 24);
const _: () = assert!(size_of::<VirtioGpuRespDisplayInfo>() == 408);
const _: () = assert!(size_of::<VirtioGpuResourceCreate2d>() == 40);
const _: () = assert!(size_of::<VirtioGpuResourceAttachBacking>() == 32);
const _: () = assert!(size_of::<VirtioGpuMemEntry>() == 16);
const _: () = assert!(size_of::<VirtioGpuSetScanout>() == 48);
const _: () = assert!(size_of::<VirtioGpuTransferToHost2d>() == 56);
const _: () = assert!(size_of::<VirtioGpuResourceFlush>() == 48);
const _: () = assert!(offset_of!(VirtioGpuTransferToHost2d, resource_id) == 48);

#[derive(Debug, Clone, Copy)]
pub struct GpuInfo {
    pub pci_device: u8,
    pub display_width: u32,
    pub display_height: u32,
    pub fb_width: u32,
    pub fb_height: u32,
}

#[derive(Clone, Copy)]
struct GopTarget {
    mmio_virt: *mut u8,
    pitch_bytes: usize,
    bpp: u16,
    red_shift: u8,
    green_shift: u8,
    blue_shift: u8,
    display_width: u32,
    display_height: u32,
}

struct VirtioGpuDevice {
    notify_addr: *mut u16,
    desc_virt: *mut VirtqDesc,
    avail_virt: *mut VirtqAvail,
    used_virt: *const VirtqUsed,
    req_phys: PhysAddr,
    req_virt: *mut u8,
    resp_phys: PhysAddr,
    resp_virt: *mut u8,
    queue_size: u16,
    last_used_idx: u16,
    fb_width: u32,
    fb_height: u32,
    fb_frames: Vec<PhysAddr>,
    gop: Option<GopTarget>,
}

// SAFETY: `VirtioGpuDevice` is only accessed while holding `VIRTIO_GPU` spinlock.
unsafe impl Send for VirtioGpuDevice {}

static VIRTIO_GPU: SpinLock<Option<VirtioGpuDevice>> = SpinLock::new(None);

fn map_mmio(phys: u64, len: u64) -> Result<u64, KernelError> {
    let page_phys = phys & !PAGE_MASK;
    let offset_in_page = phys - page_phys;
    let total = offset_in_page
        .checked_add(len.max(1))
        .ok_or(KernelError::BadAddress)?;
    let pages = ((total + PAGE_MASK) & !PAGE_MASK) / PAGE_SIZE as u64;

    let virt_base = NEXT_GPU_MMIO_VIRT.fetch_add(pages * PAGE_SIZE as u64, Ordering::Relaxed);
    let flags = PageFlags::PRESENT
        | PageFlags::WRITABLE
        | PageFlags::WRITE_THROUGH
        | PageFlags::NO_CACHE
        | PageFlags::NO_EXECUTE;

    for i in 0..pages {
        paging::map_page(
            VirtAddr(virt_base + i * PAGE_SIZE as u64),
            PhysAddr(page_phys + i * PAGE_SIZE as u64),
            flags,
        )?;
    }

    Ok(virt_base + offset_in_page)
}

struct CapLoc {
    bar: u8,
    offset: u32,
    length: u32,
    notify_mult: u32,
}

fn find_caps(addr: PciAddress) -> (Option<CapLoc>, Option<CapLoc>) {
    let status = pci::read_u16(addr, 0x06);
    if (status & (1 << 4)) == 0 {
        return (None, None);
    }
    let mut common = None;
    let mut notify = None;
    let mut cap_ptr = pci::read_u8(addr, 0x34) & 0xFC;
    for _ in 0..48 {
        if cap_ptr == 0 {
            break;
        }
        let cap_id = pci::read_u8(addr, cap_ptr);
        let next_ptr = pci::read_u8(addr, cap_ptr + 1) & 0xFC;
        if cap_id == PCI_CAP_ID_VENDOR {
            let cfg_type = pci::read_u8(addr, cap_ptr + 3);
            let bar = pci::read_u8(addr, cap_ptr + 4);
            let offset = pci::read_u32(addr, cap_ptr + 8);
            let length = pci::read_u32(addr, cap_ptr + 12);
            match cfg_type {
                VIRTIO_PCI_CAP_COMMON_CFG if common.is_none() => {
                    common = Some(CapLoc {
                        bar,
                        offset,
                        length,
                        notify_mult: 0,
                    });
                }
                VIRTIO_PCI_CAP_NOTIFY_CFG if notify.is_none() => {
                    let notify_mult = pci::read_u32(addr, cap_ptr + 16);
                    notify = Some(CapLoc {
                        bar,
                        offset,
                        length,
                        notify_mult,
                    });
                }
                _ => {}
            }
        }
        cap_ptr = next_ptr;
    }
    (common, notify)
}

impl VirtioGpuDevice {
    fn send_cmd(&mut self, req_len: usize, resp_len: usize) -> Result<u32, KernelError> {
        if req_len > PAGE_SIZE || resp_len > PAGE_SIZE {
            return Err(KernelError::InvalidArgument);
        }

        // SAFETY: `self` is exclusively locked and DMA buffers are valid 4 KiB pages.
        unsafe {
            ptr::write_volatile(
                self.desc_virt.add(0),
                VirtqDesc {
                    addr: self.req_phys.as_u64(),
                    len: req_len as u32,
                    flags: VIRTQ_DESC_F_NEXT,
                    next: 1,
                },
            );
            ptr::write_volatile(
                self.desc_virt.add(1),
                VirtqDesc {
                    addr: self.resp_phys.as_u64(),
                    len: resp_len as u32,
                    flags: VIRTQ_DESC_F_WRITE,
                    next: 0,
                },
            );

            let avail_idx = ptr::read_volatile(ptr::addr_of!((*self.avail_virt).idx));
            let ring_slot = (avail_idx % self.queue_size) as usize;
            ptr::write_volatile(ptr::addr_of_mut!((*self.avail_virt).ring[ring_slot]), 0);
            fence(Ordering::SeqCst);
            ptr::write_volatile(
                ptr::addr_of_mut!((*self.avail_virt).idx),
                avail_idx.wrapping_add(1),
            );
            fence(Ordering::SeqCst);

            ptr::write_volatile(self.notify_addr, 0);

            let mut done = false;
            for _ in 0..10_000_000u32 {
                let used_idx = ptr::read_volatile(ptr::addr_of!((*self.used_virt).idx));
                if used_idx != self.last_used_idx {
                    self.last_used_idx = used_idx;
                    done = true;
                    break;
                }
                core::hint::spin_loop();
            }
            if !done {
                return Err(KernelError::IoError);
            }
            fence(Ordering::SeqCst);

            let resp_hdr = ptr::read_volatile(self.resp_virt as *const VirtioGpuCtrlHdr);
            Ok(resp_hdr.hdr_type)
        }
    }

    fn put_pixel_unchecked(&self, x: usize, y: usize, color: u32) {
        let w = self.fb_width as usize;
        let h = self.fb_height as usize;
        if x >= w || y >= h {
            return;
        }
        let byte_off = (y * w + x) * 4;
        let frame_idx = byte_off / PAGE_SIZE;
        let in_page = byte_off % PAGE_SIZE;
        if frame_idx >= self.fb_frames.len() {
            return;
        }
        if let Ok(hhdm) = phys_to_virt(self.fb_frames[frame_idx]) {
            // SAFETY: `in_page` is 4-byte aligned and `< PAGE_SIZE` inside owned DMA frame.
            unsafe {
                ptr::write_volatile(hhdm.as_mut_ptr::<u8>().add(in_page) as *mut u32, color);
            }
        }
    }

    fn get_pixel_unchecked(&self, x: usize, y: usize) -> u32 {
        let w = self.fb_width as usize;
        let h = self.fb_height as usize;
        if x >= w || y >= h {
            return 0;
        }
        let byte_off = (y * w + x) * 4;
        let frame_idx = byte_off / PAGE_SIZE;
        let in_page = byte_off % PAGE_SIZE;
        if frame_idx >= self.fb_frames.len() {
            return 0;
        }
        if let Ok(hhdm) = phys_to_virt(self.fb_frames[frame_idx]) {
            // SAFETY: `in_page` is 4-byte aligned and `< PAGE_SIZE` inside owned DMA frame.
            unsafe { ptr::read_volatile(hhdm.as_ptr::<u8>().add(in_page) as *const u32) }
        } else {
            0
        }
    }

    fn draw_test_pattern(&self) -> Result<(), KernelError> {
        let w = self.fb_width as usize;
        let h = self.fb_height as usize;
        for y in 0..h {
            for x in 0..w {
                // BGRX: deep slate background with a cyan top banner and amber bottom stripe
                let color: u32 = if y < 32 {
                    0x00_00_D4_FF // Cyan-blue banner
                } else if y >= h - 16 {
                    0x00_FF_A0_20 // Amber footer bar
                } else if ((x / 16) + (y / 16)) % 2 == 0 {
                    0x00_18_22_2E
                } else {
                    0x00_1E_2A_38
                };
                self.put_pixel_unchecked(x, y, color);
            }
        }
        Ok(())
    }

    fn transfer_and_flush_lines(&mut self, y: u32, height: u32) -> Result<(), KernelError> {
        if y >= self.fb_height || height == 0 {
            return Ok(());
        }
        let clamped_h = height.min(self.fb_height - y);

        if let Some(gop) = self.gop {
            let max_y = (y + clamped_h).min(gop.display_height) as usize;
            let copy_w = (self.fb_width.min(gop.display_width)) as usize;
            let standard_bgrx =
                gop.bpp == 32 && gop.red_shift == 16 && gop.green_shift == 8 && gop.blue_shift == 0;
            for py in (y as usize)..max_y {
                let row_dst = unsafe { gop.mmio_virt.add(py * gop.pitch_bytes) as *mut u32 };
                for px in 0..copy_w {
                    let src = self.get_pixel_unchecked(px, py);
                    let out = if standard_bgrx {
                        src
                    } else {
                        let r = (src >> 16) & 0xFF;
                        let g = (src >> 8) & 0xFF;
                        let b = src & 0xFF;
                        (r << gop.red_shift) | (g << gop.green_shift) | (b << gop.blue_shift)
                    };
                    // SAFETY: `gop.mmio_virt` covers `display_height * pitch_bytes` and
                    // `py < display_height`, `px < copy_w <= display_width`.
                    unsafe {
                        ptr::write_volatile(row_dst.add(px), out);
                    }
                }
            }
            return Ok(());
        }

        let rect = VirtioGpuRect {
            x: 0,
            y,
            width: self.fb_width,
            height: clamped_h,
        };
        let offset = (u64::from(y) * u64::from(self.fb_width)) * 4;

        let xfer = VirtioGpuTransferToHost2d {
            hdr: VirtioGpuCtrlHdr::new(VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D),
            r: rect,
            offset,
            resource_id: RESOURCE_ID,
            padding: 0,
        };
        // SAFETY: `req_virt` is a valid 4 KiB DMA buffer.
        unsafe {
            ptr::write(self.req_virt as *mut VirtioGpuTransferToHost2d, xfer);
        }
        if self.send_cmd(
            size_of::<VirtioGpuTransferToHost2d>(),
            size_of::<VirtioGpuCtrlHdr>(),
        )? != VIRTIO_GPU_RESP_OK_NODATA
        {
            return Err(KernelError::IoError);
        }

        let flush = VirtioGpuResourceFlush {
            hdr: VirtioGpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_FLUSH),
            r: rect,
            resource_id: RESOURCE_ID,
            padding: 0,
        };
        // SAFETY: `req_virt` is a valid 4 KiB DMA buffer.
        unsafe {
            ptr::write(self.req_virt as *mut VirtioGpuResourceFlush, flush);
        }
        if self.send_cmd(
            size_of::<VirtioGpuResourceFlush>(),
            size_of::<VirtioGpuCtrlHdr>(),
        )? != VIRTIO_GPU_RESP_OK_NODATA
        {
            return Err(KernelError::IoError);
        }

        Ok(())
    }

    fn transfer_and_flush(&mut self) -> Result<(), KernelError> {
        let h = self.fb_height;
        self.transfer_and_flush_lines(0, h)
    }
}

/// Returns `(width, height)` of the active VirtIO-gpu 2D framebuffer, if initialized.
pub fn dimensions() -> Option<(u32, u32)> {
    VIRTIO_GPU
        .lock_irqsave()
        .as_ref()
        .map(|g| (g.fb_width, g.fb_height))
}

/// Fills a rectangle in the VirtIO-gpu backing framebuffer (does not flush yet).
pub fn fill_rect(x: u32, y: u32, w: u32, h: u32, color: u32) {
    let guard = VIRTIO_GPU.lock_irqsave();
    let Some(gpu) = guard.as_ref() else {
        return;
    };
    let max_x = (x.saturating_add(w)).min(gpu.fb_width) as usize;
    let max_y = (y.saturating_add(h)).min(gpu.fb_height) as usize;
    for py in (y as usize)..max_y {
        for px in (x as usize)..max_x {
            gpu.put_pixel_unchecked(px, py, color);
        }
    }
}

/// Draws an 8x8 monochrome bitmap glyph (LSB-first per row) with explicit fg/bg colors.
pub fn draw_glyph_8x8(x: u32, y: u32, glyph: &[u8; 8], fg: u32, bg: u32) {
    let guard = VIRTIO_GPU.lock_irqsave();
    let Some(gpu) = guard.as_ref() else {
        return;
    };
    for (row, &bits) in glyph.iter().enumerate() {
        let py = y as usize + row;
        for col in 0..8usize {
            let color = if (bits & (1u8 << col)) != 0 { fg } else { bg };
            gpu.put_pixel_unchecked(x as usize + col, py, color);
        }
    }
}

/// Scrolls rows `[y_start..y_end)` upward by `dy` pixels and fills the bottom `dy` rows.
pub fn scroll_rows_up(y_start: u32, y_end: u32, dy: u32, fill_color: u32) {
    let guard = VIRTIO_GPU.lock_irqsave();
    let Some(gpu) = guard.as_ref() else {
        return;
    };
    let w = gpu.fb_width as usize;
    let y0 = y_start.min(gpu.fb_height) as usize;
    let y1 = y_end.min(gpu.fb_height) as usize;
    let shift = dy as usize;
    if y1 <= y0 || shift == 0 || y0 + shift >= y1 {
        for py in y0..y1 {
            for px in 0..w {
                gpu.put_pixel_unchecked(px, py, fill_color);
            }
        }
        return;
    }
    for py in y0..(y1 - shift) {
        let src_y = py + shift;
        for px in 0..w {
            let pixel = gpu.get_pixel_unchecked(px, src_y);
            gpu.put_pixel_unchecked(px, py, pixel);
        }
    }
    for py in (y1 - shift)..y1 {
        for px in 0..w {
            gpu.put_pixel_unchecked(px, py, fill_color);
        }
    }
}

/// Transfers and flushes scanout rows `[y..y+height)` to the host display.
pub fn flush_lines(y: u32, height: u32) {
    let mut guard = VIRTIO_GPU.lock_irqsave();
    if let Some(gpu) = guard.as_mut() {
        let _ = gpu.transfer_and_flush_lines(y, height);
    }
}

/// Blits a row-major `0x00RRGGBB` pixel rectangle into the backing framebuffer (does not flush).
pub fn blit_rect(x: u32, y: u32, w: u32, h: u32, pixels: &[u32]) {
    let guard = VIRTIO_GPU.lock_irqsave();
    let Some(gpu) = guard.as_ref() else {
        return;
    };
    let max_x = x.saturating_add(w).min(gpu.fb_width) as usize;
    let max_y = y.saturating_add(h).min(gpu.fb_height) as usize;
    let src_stride = w as usize;
    for py in (y as usize)..max_y {
        let sy = py - y as usize;
        for px in (x as usize)..max_x {
            let sx = px - x as usize;
            if let Some(&rgb) = pixels.get(sy * src_stride + sx) {
                gpu.put_pixel_unchecked(px, py, rgb);
            }
        }
    }
}

/// Reads a row-major `0x00RRGGBB` pixel rectangle from the backing framebuffer.
pub fn read_rect(x: u32, y: u32, w: u32, h: u32, out: &mut [u32]) {
    let guard = VIRTIO_GPU.lock_irqsave();
    let Some(gpu) = guard.as_ref() else {
        return;
    };
    let max_x = x.saturating_add(w).min(gpu.fb_width) as usize;
    let max_y = y.saturating_add(h).min(gpu.fb_height) as usize;
    let dst_stride = w as usize;
    for py in (y as usize)..max_y {
        let dy = py - y as usize;
        for px in (x as usize)..max_x {
            let dx = px - x as usize;
            if let Some(slot) = out.get_mut(dy * dst_stride + dx) {
                *slot = gpu.get_pixel_unchecked(px, py);
            }
        }
    }
}

/// Returns total framebuffer size in bytes (`width * height * 4`), or `0` if unavailable.
pub fn size_bytes() -> usize {
    VIRTIO_GPU
        .lock_irqsave()
        .as_ref()
        .map_or(0, |g| (g.fb_width as usize) * (g.fb_height as usize) * 4)
}

/// Writes raw 32-bpp (`0x00RRGGBB`) pixel bytes into the framebuffer starting at
/// `byte_offset` and flushes the affected scanout rows to the host display.
pub fn write_pixels_at(byte_offset: usize, data: &[u8]) -> Result<usize, KernelError> {
    let mut guard = VIRTIO_GPU.lock_irqsave();
    let gpu = guard.as_mut().ok_or(KernelError::NotFound)?;
    let w = gpu.fb_width as usize;
    let h = gpu.fb_height as usize;
    let total_bytes = w * h * 4;
    if byte_offset >= total_bytes || data.is_empty() {
        return Ok(0);
    }

    let n = data.len().min(total_bytes - byte_offset);
    let mut written = 0usize;
    while written < n {
        let abs_off = byte_offset + written;
        let frame_idx = abs_off / PAGE_SIZE;
        let in_page = abs_off % PAGE_SIZE;
        if frame_idx >= gpu.fb_frames.len() {
            break;
        }
        let chunk = (n - written).min(PAGE_SIZE - in_page);
        let hhdm = phys_to_virt(gpu.fb_frames[frame_idx])?;
        // SAFETY: `in_page + chunk <= PAGE_SIZE` inside an owned 4 KiB DMA frame.
        unsafe {
            ptr::copy_nonoverlapping(
                data.as_ptr().add(written),
                hhdm.as_mut_ptr::<u8>().add(in_page),
                chunk,
            );
        }
        written += chunk;
    }

    let stride = w * 4;
    let y0 = (byte_offset / stride) as u32;
    let y1 = (((byte_offset + written).saturating_sub(1)) / stride + 1) as u32;
    gpu.transfer_and_flush_lines(y0, y1.saturating_sub(y0))?;
    Ok(written)
}

/// Transfers and flushes the entire 2D scanout resource to the host display.
pub fn flush_all() -> Result<(), KernelError> {
    let mut guard = VIRTIO_GPU.lock_irqsave();
    let gpu = guard.as_mut().ok_or(KernelError::NotFound)?;
    gpu.transfer_and_flush()
}

/// Returns a cloned slice of physical backing frames `[page_offset .. page_offset + page_count)`
/// for zero-copy userland `mmap` of `/dev/fb0`, or `None` if out of bounds or uninitialized.
pub fn fb_frames_slice(page_offset: usize, page_count: usize) -> Option<Vec<PhysAddr>> {
    if page_count == 0 {
        return None;
    }
    let guard = VIRTIO_GPU.lock_irqsave();
    let gpu = guard.as_ref()?;
    let end = page_offset.checked_add(page_count)?;
    if end > gpu.fb_frames.len() {
        return None;
    }
    Some(gpu.fb_frames[page_offset..end].to_vec())
}

/// Reads raw 32-bpp (`0x00RRGGBB`) pixel bytes from the framebuffer starting at `byte_offset`.
pub fn read_pixels_at(byte_offset: usize, out: &mut [u8]) -> Result<usize, KernelError> {
    let guard = VIRTIO_GPU.lock_irqsave();
    let gpu = guard.as_ref().ok_or(KernelError::NotFound)?;
    let total_bytes = (gpu.fb_width as usize) * (gpu.fb_height as usize) * 4;
    if byte_offset >= total_bytes || out.is_empty() {
        return Ok(0);
    }
    let n = out.len().min(total_bytes - byte_offset);
    let mut copied = 0usize;
    while copied < n {
        let abs_off = byte_offset + copied;
        let frame_idx = abs_off / PAGE_SIZE;
        let in_page = abs_off % PAGE_SIZE;
        if frame_idx >= gpu.fb_frames.len() {
            break;
        }
        let chunk = (n - copied).min(PAGE_SIZE - in_page);
        let hhdm = phys_to_virt(gpu.fb_frames[frame_idx])?;
        // SAFETY: `in_page + chunk <= PAGE_SIZE` inside an owned 4 KiB DMA frame.
        unsafe {
            ptr::copy_nonoverlapping(
                hhdm.as_ptr::<u8>().add(in_page),
                out.as_mut_ptr().add(copied),
                chunk,
            );
        }
        copied += chunk;
    }
    Ok(copied)
}

/// Renders an ASCII byte slice at `(x, y)` using the 8x8 console font (`12`-px line box
/// when `bg_rgb.is_some()`), supporting both `TRANSPARENT` (`bg_rgb = None`) and `OPAQUE`
/// (`bg_rgb = Some(bg)`) background modes, and flushes the affected scanout rows once.
pub fn draw_text_and_flush(
    x: u32,
    y: u32,
    text: &[u8],
    fg_rgb: u32,
    bg_rgb: Option<u32>,
) -> Result<(), KernelError> {
    let mut guard = VIRTIO_GPU.lock_irqsave();
    let gpu = guard.as_mut().ok_or(KernelError::NotFound)?;
    if x >= gpu.fb_width || y >= gpu.fb_height || text.is_empty() {
        return Ok(());
    }
    let box_h: u32 = if bg_rgb.is_some() { 10 } else { 8 };
    let max_y = y.saturating_add(box_h).min(gpu.fb_height);

    for (idx, &ch) in text.iter().enumerate() {
        let Some(cx) = x.checked_add((idx as u32).saturating_mul(8)) else {
            break;
        };
        if cx >= gpu.fb_width {
            break;
        }
        if let Some(bg) = bg_rgb {
            let cell_max_x = cx.saturating_add(8).min(gpu.fb_width);
            for py in (y as usize)..(max_y as usize) {
                for px in (cx as usize)..(cell_max_x as usize) {
                    gpu.put_pixel_unchecked(px, py, bg);
                }
            }
        }
        let glyph = crate::drivers::fb_console::glyph_for(ch);
        let gy_base = if bg_rgb.is_some() { y.saturating_add(1) } else { y };
        for (row, &bits) in glyph.iter().enumerate() {
            let py = gy_base as usize + row;
            if py >= gpu.fb_height as usize {
                break;
            }
            for col in 0..8usize {
                let px = cx as usize + col;
                if px >= gpu.fb_width as usize {
                    break;
                }
                if (bits & (1u8 << col)) != 0 {
                    gpu.put_pixel_unchecked(px, py, fg_rgb);
                }
            }
        }
    }

    gpu.transfer_and_flush_lines(y, max_y.saturating_sub(y))
}

/// Fills a rectangle `(x, y, w, h)` with `color` (`0x00RRGGBB`) and flushes it immediately.
pub fn draw_rect_and_flush(x: u32, y: u32, w: u32, h: u32, color: u32) -> Result<(), KernelError> {
    let mut guard = VIRTIO_GPU.lock_irqsave();
    let gpu = guard.as_mut().ok_or(KernelError::NotFound)?;
    if x >= gpu.fb_width || y >= gpu.fb_height || w == 0 || h == 0 {
        return Ok(());
    }
    let max_x = x.saturating_add(w).min(gpu.fb_width);
    let max_y = y.saturating_add(h).min(gpu.fb_height);
    for py in (y as usize)..(max_y as usize) {
        for px in (x as usize)..(max_x as usize) {
            gpu.put_pixel_unchecked(px, py, color);
        }
    }
    gpu.transfer_and_flush_lines(y, max_y - y)
}

/// Initializes a Limine UEFI GOP / VESA linear framebuffer fallback using an
/// HHDM RAM shadow buffer so `/dev/fb0`, the console, and Wayland/GTK3 work
/// identically on bare-metal laptops without `virtio-gpu-pci`.
#[allow(clippy::too_many_arguments)]
pub fn init_linear_framebuffer(
    addr: *mut u8,
    width: u32,
    height: u32,
    pitch: u32,
    bpp: u16,
    red_shift: u8,
    green_shift: u8,
    blue_shift: u8,
) -> Result<GpuInfo, KernelError> {
    if addr.is_null() || bpp != 32 || width < 320 || height < 200 || pitch < width.saturating_mul(4)
    {
        return Err(KernelError::InvalidArgument);
    }

    let fb_width = width.min(1280);
    let fb_height = height.min(800);
    let fb_bytes = (fb_width as usize) * (fb_height as usize) * 4;
    let fb_pages = fb_bytes.div_ceil(PAGE_SIZE);

    let mut fb_frames = Vec::with_capacity(fb_pages);
    for _ in 0..fb_pages {
        fb_frames.push(frame::alloc_zeroed_frame()?);
    }

    let mut gpu = VirtioGpuDevice {
        notify_addr: ptr::null_mut(),
        desc_virt: ptr::null_mut(),
        avail_virt: ptr::null_mut(),
        used_virt: ptr::null(),
        req_phys: PhysAddr(0),
        req_virt: ptr::null_mut(),
        resp_phys: PhysAddr(0),
        resp_virt: ptr::null_mut(),
        queue_size: 0,
        last_used_idx: 0,
        fb_width,
        fb_height,
        fb_frames,
        gop: Some(GopTarget {
            mmio_virt: addr,
            pitch_bytes: pitch as usize,
            bpp,
            red_shift,
            green_shift,
            blue_shift,
            display_width: width,
            display_height: height,
        }),
    };

    for py in 0..(fb_height as usize) {
        for px in 0..(fb_width as usize) {
            gpu.put_pixel_unchecked(px, py, 0x0010_1824);
        }
    }
    gpu.transfer_and_flush()?;

    *VIRTIO_GPU.lock_irqsave() = Some(gpu);

    Ok(GpuInfo {
        pci_device: 0xFF,
        display_width: width,
        display_height: height,
        fb_width,
        fb_height,
    })
}

/// Discovers and initializes `virtio-gpu-pci`, queries display info, creates a
/// 2D scanout resource, renders a test pattern, and flushes it to the host display.
pub fn init() -> Result<GpuInfo, KernelError> {
    let dev = pci::find_device(VIRTIO_VENDOR_ID, &VIRTIO_GPU_DEVICE_IDS)
        .ok_or(KernelError::NotFound)?;
    pci::enable_bus_master(dev.addr);

    let (common_cap, notify_cap) = find_caps(dev.addr);
    let common_cap = common_cap.ok_or(KernelError::NotSupported)?;
    let notify_cap = notify_cap.ok_or(KernelError::NotSupported)?;

    let common_bar = pci::read_mmio_bar(dev.addr, common_cap.bar).ok_or(KernelError::IoError)?;
    let notify_bar = pci::read_mmio_bar(dev.addr, notify_cap.bar).ok_or(KernelError::IoError)?;

    let common_va = map_mmio(
        common_bar + u64::from(common_cap.offset),
        u64::from(common_cap.length),
    )?;
    let notify_va = map_mmio(
        notify_bar + u64::from(notify_cap.offset),
        u64::from(notify_cap.length),
    )?;

    let common = common_va as *mut VirtioPciCommonCfg;

    let ring_phys = frame::alloc_zeroed_frame()?;
    let used_phys = frame::alloc_zeroed_frame()?;
    let req_phys = frame::alloc_zeroed_frame()?;
    let resp_phys = frame::alloc_zeroed_frame()?;

    let ring_virt = phys_to_virt(ring_phys)?.as_mut_ptr::<u8>();
    let used_virt = phys_to_virt(used_phys)?.as_mut_ptr::<VirtqUsed>();
    let req_virt = phys_to_virt(req_phys)?.as_mut_ptr::<u8>();
    let resp_virt = phys_to_virt(resp_phys)?.as_mut_ptr::<u8>();

    let desc_phys = ring_phys.as_u64();
    let avail_phys = ring_phys.as_u64() + (QUEUE_SIZE * size_of::<VirtqDesc>()) as u64;
    let desc_virt = ring_virt as *mut VirtqDesc;
    // SAFETY: `ring_virt` is a 4 KiB DMA frame; avail starts at offset 256.
    let avail_virt =
        unsafe { ring_virt.add(QUEUE_SIZE * size_of::<VirtqDesc>()) } as *mut VirtqAvail;

    let (queue_size, queue_notify_off) = {
        // SAFETY: `common` points to mapped uncacheable VirtIO PCI MMIO registers.
        unsafe {
            ptr::write_volatile(ptr::addr_of_mut!((*common).device_status), 0);
            for _ in 0..10_000 {
                if ptr::read_volatile(ptr::addr_of!((*common).device_status)) == 0 {
                    break;
                }
                core::hint::spin_loop();
            }

            ptr::write_volatile(
                ptr::addr_of_mut!((*common).device_status),
                STATUS_ACKNOWLEDGE | STATUS_DRIVER,
            );
            ptr::write_volatile(ptr::addr_of_mut!((*common).driver_feature_select), 0);
            ptr::write_volatile(ptr::addr_of_mut!((*common).driver_feature), 0);
            ptr::write_volatile(ptr::addr_of_mut!((*common).driver_feature_select), 1);
            ptr::write_volatile(ptr::addr_of_mut!((*common).driver_feature), 1);

            ptr::write_volatile(
                ptr::addr_of_mut!((*common).device_status),
                STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_FEATURES_OK,
            );
            if (ptr::read_volatile(ptr::addr_of!((*common).device_status)) & STATUS_FEATURES_OK)
                == 0
            {
                return Err(KernelError::IoError);
            }

            ptr::write_volatile(ptr::addr_of_mut!((*common).queue_select), 0);
            let max_q = ptr::read_volatile(ptr::addr_of!((*common).queue_size));
            if max_q < 4 {
                return Err(KernelError::IoError);
            }
            let qsize = (max_q as usize).min(QUEUE_SIZE) as u16;
            ptr::write_volatile(ptr::addr_of_mut!((*common).queue_size), qsize);
            ptr::write_volatile(ptr::addr_of_mut!((*common).queue_desc), desc_phys);
            ptr::write_volatile(ptr::addr_of_mut!((*common).queue_driver), avail_phys);
            ptr::write_volatile(ptr::addr_of_mut!((*common).queue_device), used_phys.as_u64());
            ptr::write_volatile(ptr::addr_of_mut!((*common).queue_enable), 1);
            let q_notify_off = ptr::read_volatile(ptr::addr_of!((*common).queue_notify_off));

            ptr::write_volatile(
                ptr::addr_of_mut!((*common).device_status),
                STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_FEATURES_OK | STATUS_DRIVER_OK,
            );
            (qsize, q_notify_off)
        }
    };

    let notify_addr =
        (notify_va + u64::from(queue_notify_off) * u64::from(notify_cap.notify_mult)) as *mut u16;

    let mut gpu = VirtioGpuDevice {
        notify_addr,
        desc_virt,
        avail_virt,
        used_virt,
        req_phys,
        req_virt,
        resp_phys,
        resp_virt,
        queue_size,
        last_used_idx: 0,
        fb_width: 0,
        fb_height: 0,
        fb_frames: Vec::new(),
        gop: None,
    };

    // 1. GET_DISPLAY_INFO
    // SAFETY: `req_virt` is a valid 4 KiB DMA buffer.
    unsafe {
        ptr::write(
            gpu.req_virt as *mut VirtioGpuCtrlHdr,
            VirtioGpuCtrlHdr::new(VIRTIO_GPU_CMD_GET_DISPLAY_INFO),
        );
    }
    let resp_type = gpu.send_cmd(
        size_of::<VirtioGpuCtrlHdr>(),
        size_of::<VirtioGpuRespDisplayInfo>(),
    )?;
    if resp_type != VIRTIO_GPU_RESP_OK_DISPLAY_INFO {
        return Err(KernelError::IoError);
    }
    // SAFETY: `resp_virt` holds a valid `VirtioGpuRespDisplayInfo`.
    let disp = unsafe { ptr::read_volatile(gpu.resp_virt as *const VirtioGpuRespDisplayInfo) };
    let display_width = if disp.pmodes[0].r.width > 0 {
        disp.pmodes[0].r.width
    } else {
        640
    };
    let display_height = if disp.pmodes[0].r.height > 0 {
        disp.pmodes[0].r.height
    } else {
        360
    };

    // Clamp 2D backing framebuffer to 640x360 (225 x 4 KiB frames => 3600 B attach table < 4 KiB).
    let fb_width = display_width.min(640);
    let fb_height = display_height.min(360);
    let fb_bytes = (fb_width as usize) * (fb_height as usize) * 4;
    let fb_pages = fb_bytes.div_ceil(PAGE_SIZE);

    let mut fb_frames = Vec::with_capacity(fb_pages);
    for _ in 0..fb_pages {
        fb_frames.push(frame::alloc_zeroed_frame()?);
    }
    gpu.fb_width = fb_width;
    gpu.fb_height = fb_height;
    gpu.fb_frames = fb_frames;

    // 2. RESOURCE_CREATE_2D
    let create_cmd = VirtioGpuResourceCreate2d {
        hdr: VirtioGpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_CREATE_2D),
        resource_id: RESOURCE_ID,
        format: VIRTIO_GPU_FORMAT_B8G8R8X8_UNORM,
        width: fb_width,
        height: fb_height,
    };
    // SAFETY: `req_virt` is a valid 4 KiB DMA buffer.
    unsafe {
        ptr::write(gpu.req_virt as *mut VirtioGpuResourceCreate2d, create_cmd);
    }
    if gpu.send_cmd(
        size_of::<VirtioGpuResourceCreate2d>(),
        size_of::<VirtioGpuCtrlHdr>(),
    )? != VIRTIO_GPU_RESP_OK_NODATA
    {
        return Err(KernelError::IoError);
    }

    // 3. RESOURCE_ATTACH_BACKING (scatter-gather list of 4 KiB frames)
    let attach_hdr = VirtioGpuResourceAttachBacking {
        hdr: VirtioGpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING),
        resource_id: RESOURCE_ID,
        nr_entries: gpu.fb_frames.len() as u32,
    };
    let attach_len = size_of::<VirtioGpuResourceAttachBacking>()
        + gpu.fb_frames.len() * size_of::<VirtioGpuMemEntry>();
    if attach_len > PAGE_SIZE {
        return Err(KernelError::OutOfMemory);
    }
    // SAFETY: `attach_len <= PAGE_SIZE` inside `req_virt`.
    unsafe {
        ptr::write(
            gpu.req_virt as *mut VirtioGpuResourceAttachBacking,
            attach_hdr,
        );
        let entries_ptr = gpu
            .req_virt
            .add(size_of::<VirtioGpuResourceAttachBacking>())
            as *mut VirtioGpuMemEntry;
        for (i, &phys) in gpu.fb_frames.iter().enumerate() {
            ptr::write(
                entries_ptr.add(i),
                VirtioGpuMemEntry {
                    addr: phys.as_u64(),
                    length: PAGE_SIZE as u32,
                    padding: 0,
                },
            );
        }
    }
    if gpu.send_cmd(attach_len, size_of::<VirtioGpuCtrlHdr>())? != VIRTIO_GPU_RESP_OK_NODATA {
        return Err(KernelError::IoError);
    }

    // 4. SET_SCANOUT
    let scanout = VirtioGpuSetScanout {
        hdr: VirtioGpuCtrlHdr::new(VIRTIO_GPU_CMD_SET_SCANOUT),
        r: VirtioGpuRect {
            x: 0,
            y: 0,
            width: fb_width,
            height: fb_height,
        },
        scanout_id: 0,
        resource_id: RESOURCE_ID,
    };
    // SAFETY: `req_virt` is a valid 4 KiB DMA buffer.
    unsafe {
        ptr::write(gpu.req_virt as *mut VirtioGpuSetScanout, scanout);
    }
    if gpu.send_cmd(
        size_of::<VirtioGpuSetScanout>(),
        size_of::<VirtioGpuCtrlHdr>(),
    )? != VIRTIO_GPU_RESP_OK_NODATA
    {
        return Err(KernelError::IoError);
    }

    // 5. Render test pattern, transfer to host 2D, and flush scanout!
    gpu.draw_test_pattern()?;
    gpu.transfer_and_flush()?;

    *VIRTIO_GPU.lock_irqsave() = Some(gpu);

    Ok(GpuInfo {
        pci_device: dev.addr.device,
        display_width,
        display_height,
        fb_width,
        fb_height,
    })
}
