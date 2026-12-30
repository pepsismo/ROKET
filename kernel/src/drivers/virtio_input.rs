use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::mem::size_of;
use core::ptr;
use core::sync::atomic::{AtomicU16, AtomicU64, Ordering, fence};

use crate::arch::x86_64::idt;
use crate::drivers::pci::{self, PciAddress};
use crate::error::KernelError;
use crate::mm::paging::{self, PageFlags};
use crate::mm::{PAGE_MASK, PAGE_SIZE, PhysAddr, VirtAddr, frame, phys_to_virt};
use crate::object::{KernelObject, ObjectKind};
use crate::sync::spinlock::SpinLock;

const VIRTIO_VENDOR_ID: u16 = 0x1AF4;
const VIRTIO_INPUT_DEVICE_ID: u16 = 0x1052;
const MAX_INPUT_DEVS: usize = 2;
const QUEUE_SIZE: usize = 16;
const MAX_EVENT_QUEUE: usize = 128;

const VIRTIO_PCI_CAP_COMMON_CFG: u8 = 1;
const VIRTIO_PCI_CAP_NOTIFY_CFG: u8 = 2;
const VIRTIO_PCI_CAP_DEVICE_CFG: u8 = 4;

const VIRTIO_STATUS_ACKNOWLEDGE: u8 = 1;
const VIRTIO_STATUS_DRIVER: u8 = 2;
const VIRTIO_STATUS_DRIVER_OK: u8 = 4;
const VIRTIO_STATUS_FEATURES_OK: u8 = 8;

const VRING_DESC_F_WRITE: u16 = 2;

const VIRTIO_INPUT_CFG_ID_NAME: u8 = 0x01;
const VIRTIO_INPUT_MMIO_BASE: u64 = 0xFFFF_A400_0000_0000;
static NEXT_INPUT_MMIO_VIRT: AtomicU64 = AtomicU64::new(VIRTIO_INPUT_MMIO_BASE);

fn map_mmio(phys: u64, len: u64) -> Option<usize> {
    let page_phys = phys & !PAGE_MASK;
    let offset_in_page = phys - page_phys;
    let total = offset_in_page.checked_add(len.max(1))?;
    let pages = ((total + PAGE_MASK) & !PAGE_MASK) / PAGE_SIZE as u64;
    let virt_base = NEXT_INPUT_MMIO_VIRT.fetch_add(pages * PAGE_SIZE as u64, Ordering::Relaxed);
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
        )
        .ok()?;
    }
    Some((virt_base + offset_in_page) as usize)
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct InputEvent {
    pub event_type: u16,
    pub code: u16,
    pub value: u32,
}

const _: () = assert!(size_of::<InputEvent>() == 8);

#[repr(C)]
#[derive(Clone, Copy, Default)]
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
#[derive(Clone, Copy, Default)]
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

struct VirtioInputDevice {
    name: String,
    is_keyboard: bool,
    notify_base: usize,
    notify_off_mul: u32,
    queue_notify_off: u16,
    desc_ptr: *mut VirtqDesc,
    avail_ptr: *mut VirtqAvail,
    used_ptr: *const VirtqUsed,
    event_buf_ptr: *const InputEvent,
    event_buf_phys: u64,
    last_used_idx: u16,
    pending: VecDeque<(InputEvent, u64)>,
}

// SAFETY: Access to raw pointers is serialized exclusively by `VIRTIO_INPUTS` `SpinLock`
// and points to owned DMA frames mapped via HHDM for the lifetime of the kernel.
unsafe impl Send for VirtioInputDevice {}

static VIRTIO_INPUTS: SpinLock<Vec<VirtioInputDevice>> = SpinLock::new(Vec::new());
static NEXT_EVENT_ID: AtomicU16 = AtomicU16::new(0);

#[inline]
unsafe fn mmio_read8(addr: usize) -> u8 {
    // SAFETY: Caller ensures `addr` is a valid HHDM-mapped VirtIO MMIO register.
    unsafe { ptr::read_volatile(addr as *const u8) }
}

#[inline]
unsafe fn mmio_read16(addr: usize) -> u16 {
    // SAFETY: Caller ensures `addr` is a valid HHDM-mapped VirtIO MMIO register.
    unsafe { ptr::read_volatile(addr as *const u16) }
}

#[inline]
unsafe fn mmio_write8(addr: usize, val: u8) {
    // SAFETY: Caller ensures `addr` is a valid HHDM-mapped VirtIO MMIO register.
    unsafe { ptr::write_volatile(addr as *mut u8, val) }
}

#[inline]
unsafe fn mmio_write16(addr: usize, val: u16) {
    // SAFETY: Caller ensures `addr` is a valid HHDM-mapped VirtIO MMIO register.
    unsafe { ptr::write_volatile(addr as *mut u16, val) }
}

#[inline]
unsafe fn mmio_write32(addr: usize, val: u32) {
    // SAFETY: Caller ensures `addr` is a valid HHDM-mapped VirtIO MMIO register.
    unsafe { ptr::write_volatile(addr as *mut u32, val) }
}

#[inline]
unsafe fn mmio_write64(addr: usize, val: u64) {
    // SAFETY: Caller ensures `addr` is a valid HHDM-mapped VirtIO MMIO register.
    unsafe {
        ptr::write_volatile(addr as *mut u32, val as u32);
        ptr::write_volatile((addr + 4) as *mut u32, (val >> 32) as u32);
    }
}

fn find_caps(addr: PciAddress) -> Option<(usize, usize, u32, usize)> {
    let status = pci::read_u16(addr, 0x06);
    if (status & (1 << 4)) == 0 {
        return None;
    }
    let mut cap = pci::read_u8(addr, 0x34) & !0x3;
    let mut common = None;
    let mut notify = None;
    let mut notify_mul = 0u32;
    let mut dev_cfg = None;
    for _ in 0..32 {
        if cap == 0 {
            break;
        }
        let id = pci::read_u8(addr, cap);
        let next = pci::read_u8(addr, cap + 1) & !0x3;
        if id == 0x09 {
            let cfg_type = pci::read_u8(addr, cap + 3);
            let bar = pci::read_u8(addr, cap + 4);
            let off = pci::read_u32(addr, cap + 8) as usize;
            if let Some(bar_phys) = pci::read_mmio_bar(addr, bar) {
                let len = pci::read_u32(addr, cap + 12) as u64;
                let va = map_mmio(bar_phys + off as u64, len.max(0x40))?;
                match cfg_type {
                    VIRTIO_PCI_CAP_COMMON_CFG => common = Some(va),
                    VIRTIO_PCI_CAP_NOTIFY_CFG => {
                        notify = Some(va);
                        notify_mul = pci::read_u32(addr, cap + 16);
                    }
                    VIRTIO_PCI_CAP_DEVICE_CFG => dev_cfg = Some(va),
                    _ => {}
                }
            }
        }
        cap = next;
    }
    Some((common?, notify?, notify_mul, dev_cfg?))
}

impl VirtioInputDevice {
    fn poll_hardware(&mut self) {
        fence(Ordering::Acquire);
        // SAFETY: `used_ptr` points to an owned DMA frame updated by the VirtIO device.
        let used_idx = unsafe { ptr::read_volatile(&(*self.used_ptr).idx) };
        while self.last_used_idx != used_idx {
            let slot = (self.last_used_idx as usize) % QUEUE_SIZE;
            // SAFETY: `slot < QUEUE_SIZE` inside owned DMA ring.
            let elem = unsafe { ptr::read_volatile(&(*self.used_ptr).ring[slot]) };
            let desc_id = (elem.id as usize) % QUEUE_SIZE;
            // SAFETY: `desc_id < QUEUE_SIZE` inside owned DMA event buffer.
            let ev = unsafe { ptr::read_volatile(self.event_buf_ptr.add(desc_id)) };
            let ts = idt::timer_ticks().saturating_mul(10_000_000);
            if self.pending.len() >= MAX_EVENT_QUEUE {
                let _ = self.pending.pop_front();
            }
            self.pending.push_back((ev, ts));

            // Re-post descriptor to avail ring
            // SAFETY: Updating owned DMA avail ring while holding `VIRTIO_INPUTS` lock.
            unsafe {
                let desc = self.desc_ptr.add(desc_id);
                (*desc).addr = self.event_buf_phys + (desc_id * size_of::<InputEvent>()) as u64;
                (*desc).len = size_of::<InputEvent>() as u32;
                (*desc).flags = VRING_DESC_F_WRITE;
                (*desc).next = 0;

                let aidx = ptr::read_volatile(&(*self.avail_ptr).idx);
                (*self.avail_ptr).ring[(aidx as usize) % QUEUE_SIZE] = desc_id as u16;
                fence(Ordering::Release);
                ptr::write_volatile(&mut (*self.avail_ptr).idx, aidx.wrapping_add(1));
                mmio_write16(
                    self.notify_base + (self.queue_notify_off as usize) * (self.notify_off_mul as usize),
                    0,
                );
            }
            self.last_used_idx = self.last_used_idx.wrapping_add(1);
        }
    }
}

/// Scans bus 0 for modern `virtio-input` PCI devices (`0x1AF4:0x1052`) and initializes up to 2.
pub fn init() -> usize {
    let found = pci::find_all_devices(VIRTIO_VENDOR_ID, &[VIRTIO_INPUT_DEVICE_ID]);
    let mut devs = VIRTIO_INPUTS.lock_irqsave();
    for dev in found.into_iter().take(MAX_INPUT_DEVS) {
        pci::enable_bus_master(dev.addr);
        let Some((common, notify, notify_mul, dev_cfg)) = find_caps(dev.addr) else {
            continue;
        };
        let Ok(ring_phys) = frame::alloc_frame() else {
            continue;
        };
        let Ok(buf_phys) = frame::alloc_frame() else {
            let _ = frame::dealloc_frame(ring_phys);
            continue;
        };
        let (Ok(ring_va), Ok(buf_va)) = (phys_to_virt(ring_phys), phys_to_virt(buf_phys)) else {
            let _ = frame::dealloc_frame(ring_phys);
            let _ = frame::dealloc_frame(buf_phys);
            continue;
        };

        // SAFETY: Writing HHDM-mapped VirtIO common/device cfg and newly allocated DMA frames.
        let name = unsafe {
            ptr::write_bytes(ring_va.as_mut_ptr::<u8>(), 0, PAGE_SIZE);
            ptr::write_bytes(buf_va.as_mut_ptr::<u8>(), 0, PAGE_SIZE);

            // Reset + acknowledge + driver + features
            mmio_write8(common + 0x14, 0);
            mmio_write8(common + 0x14, VIRTIO_STATUS_ACKNOWLEDGE | VIRTIO_STATUS_DRIVER);
            mmio_write32(common + 0x00, 1); // driver_feature_select = 1 (VIRTIO_F_VERSION_1)
            mmio_write32(common + 0x04, 1);
            mmio_write8(
                common + 0x14,
                VIRTIO_STATUS_ACKNOWLEDGE | VIRTIO_STATUS_DRIVER | VIRTIO_STATUS_FEATURES_OK,
            );
            if (mmio_read8(common + 0x14) & VIRTIO_STATUS_FEATURES_OK) == 0 {
                let _ = frame::dealloc_frame(ring_phys);
                let _ = frame::dealloc_frame(buf_phys);
                continue;
            }

            // Read device name from config space
            mmio_write8(dev_cfg + 0, VIRTIO_INPUT_CFG_ID_NAME);
            mmio_write8(dev_cfg + 1, 0);
            fence(Ordering::SeqCst);
            let sz = (mmio_read8(dev_cfg + 2) as usize).min(63);
            let mut nbuf = [0u8; 64];
            for i in 0..sz {
                nbuf[i] = mmio_read8(dev_cfg + 8 + i);
            }
            let dev_name = core::str::from_utf8(&nbuf[..sz])
                .unwrap_or("VirtIO Input")
                .trim_end_matches('\0');
            let name = String::from(if dev_name.is_empty() {
                "VirtIO Input"
            } else {
                dev_name
            });

            // Setup queue 0 (eventq)
            let desc_phys = ring_phys.as_u64();
            let avail_phys = desc_phys + 0x200;
            let used_phys = desc_phys + 0x400;
            let desc_ptr = ring_va.as_mut_ptr::<VirtqDesc>();
            let avail_ptr = (ring_va.as_u64() as usize + 0x200) as *mut VirtqAvail;
            let used_ptr = (ring_va.as_u64() as usize + 0x400) as *const VirtqUsed;

            mmio_write16(common + 0x16, 0); // queue_select = 0
            let qmax = mmio_read16(common + 0x18);
            if qmax < QUEUE_SIZE as u16 {
                let _ = frame::dealloc_frame(ring_phys);
                let _ = frame::dealloc_frame(buf_phys);
                continue;
            }
            mmio_write16(common + 0x18, QUEUE_SIZE as u16);
            mmio_write64(common + 0x20, desc_phys);
            mmio_write64(common + 0x28, avail_phys);
            mmio_write64(common + 0x30, used_phys);
            let q_notify_off = mmio_read16(common + 0x1E);
            mmio_write16(common + 0x1C, 1); // queue_enable = 1

            for i in 0..QUEUE_SIZE {
                let d = desc_ptr.add(i);
                (*d).addr = buf_phys.as_u64() + (i * size_of::<InputEvent>()) as u64;
                (*d).len = size_of::<InputEvent>() as u32;
                (*d).flags = VRING_DESC_F_WRITE;
                (*d).next = 0;
                (*avail_ptr).ring[i] = i as u16;
            }
            fence(Ordering::Release);
            ptr::write_volatile(&mut (*avail_ptr).idx, QUEUE_SIZE as u16);

            mmio_write8(
                common + 0x14,
                VIRTIO_STATUS_ACKNOWLEDGE
                    | VIRTIO_STATUS_DRIVER
                    | VIRTIO_STATUS_FEATURES_OK
                    | VIRTIO_STATUS_DRIVER_OK,
            );
            mmio_write16(notify + (q_notify_off as usize) * (notify_mul as usize), 0);

            let is_keyboard = name.contains("Keyboard") || name.contains("keyboard");
            devs.push(VirtioInputDevice {
                name: name.clone(),
                is_keyboard,
                notify_base: notify,
                notify_off_mul: notify_mul,
                queue_notify_off: q_notify_off,
                desc_ptr,
                avail_ptr,
                used_ptr,
                event_buf_ptr: buf_va.as_ptr::<InputEvent>(),
                event_buf_phys: buf_phys.as_u64(),
                last_used_idx: 0,
                pending: VecDeque::new(),
            });
            name
        };
        let _ = NEXT_EVENT_ID.fetch_add(1, Ordering::Relaxed);
        let _ = name;
    }
    devs.len()
}

pub fn device_count() -> usize {
    VIRTIO_INPUTS.lock_irqsave().len()
}

pub fn device_info(idx: usize) -> Option<(String, bool)> {
    let devs = VIRTIO_INPUTS.lock_irqsave();
    let d = devs.get(idx)?;
    Some((d.name.clone(), d.is_keyboard))
}

pub fn has_events(idx: usize) -> bool {
    let mut devs = VIRTIO_INPUTS.lock_irqsave();
    let Some(d) = devs.get_mut(idx) else {
        return false;
    };
    d.poll_hardware();
    !d.pending.is_empty()
}

pub fn pop_event(idx: usize) -> Option<(InputEvent, u64)> {
    let mut devs = VIRTIO_INPUTS.lock_irqsave();
    let d = devs.get_mut(idx)?;
    d.poll_hardware();
    d.pending.pop_front()
}

/// Neutral evdev stream node for `/dev/input/event1`+ backed by `virtio-input`.
pub struct VirtioInputNode {
    index: usize,
}

impl VirtioInputNode {
    pub fn new(index: usize) -> Self {
        Self { index }
    }
}

impl KernelObject for VirtioInputNode {
    fn kind(&self) -> ObjectKind {
        ObjectKind::File
    }

    fn poll_status(&self) -> (bool, bool) {
        (has_events(self.index), true)
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        self.read_with_mode(buf, false)
    }

    fn read_with_mode(&self, buf: &mut [u8], nonblock: bool) -> Result<usize, KernelError> {
        if buf.len() < 24 {
            return Err(KernelError::InvalidArgument);
        }
        let max_records = buf.len() / 24;
        loop {
            let mut written = 0usize;
            for i in 0..max_records {
                let Some((ev, ts_ns)) = pop_event(self.index) else {
                    break;
                };
                let sec = (ts_ns / 1_000_000_000) as i64;
                let usec = ((ts_ns % 1_000_000_000) / 1_000) as i64;
                let dst = &mut buf[i * 24..(i + 1) * 24];
                dst[0..8].copy_from_slice(&sec.to_le_bytes());
                dst[8..16].copy_from_slice(&usec.to_le_bytes());
                dst[16..18].copy_from_slice(&ev.event_type.to_le_bytes());
                dst[18..20].copy_from_slice(&ev.code.to_le_bytes());
                dst[20..24].copy_from_slice(&ev.value.to_le_bytes());
                written += 24;
            }
            if written > 0 {
                return Ok(written);
            }
            if nonblock {
                return Err(KernelError::WouldBlock);
            }
            crate::task::yield_now();
        }
    }

    fn input_device_info(&self) -> Option<(String, bool)> {
        device_info(self.index)
    }
}
