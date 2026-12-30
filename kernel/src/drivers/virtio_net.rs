use core::mem::{offset_of, size_of};
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering, fence};

use crate::drivers::pci::{self, PciAddress};
use crate::error::KernelError;
use crate::mm::paging::{self, PageFlags};
use crate::mm::{PAGE_MASK, PAGE_SIZE, PhysAddr, VirtAddr, frame, phys_to_virt};
use crate::sync::spinlock::SpinLock;

const VIRTIO_VENDOR_ID: u16 = 0x1AF4;
const VIRTIO_NET_DEVICE_IDS: [u16; 2] = [0x1041, 0x1000];

const PCI_CAP_ID_VENDOR: u8 = 0x09;
const VIRTIO_PCI_CAP_COMMON_CFG: u8 = 1;
const VIRTIO_PCI_CAP_NOTIFY_CFG: u8 = 2;
const VIRTIO_PCI_CAP_ISR_CFG: u8 = 3;
const VIRTIO_PCI_CAP_DEVICE_CFG: u8 = 4;

const STATUS_ACKNOWLEDGE: u8 = 1;
const STATUS_DRIVER: u8 = 2;
const STATUS_DRIVER_OK: u8 = 4;
const STATUS_FEATURES_OK: u8 = 8;

const VIRTIO_NET_F_MAC: u32 = 1 << 5;

const VIRTQ_DESC_F_WRITE: u16 = 2;
const QUEUE_SIZE: usize = 8;

pub const MAX_ETH_FRAME: usize = 1520;

const VIRTIO_NET_MMIO_BASE: u64 = 0xFFFF_A300_0000_0000;
static NEXT_NET_MMIO_VIRT: AtomicU64 = AtomicU64::new(VIRTIO_NET_MMIO_BASE);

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

/// VirtIO 1.0 network packet header (`VIRTIO_F_VERSION_1` always uses 12-byte header).
#[repr(C)]
#[derive(Clone, Copy)]
struct VirtioNetHdr {
    flags: u8,
    gso_type: u8,
    hdr_len: u16,
    gso_size: u16,
    csum_start: u16,
    csum_offset: u16,
    num_buffers: u16,
}

const _: () = assert!(size_of::<VirtioNetHdr>() == 12);
const _: () = assert!(offset_of!(VirtioNetHdr, num_buffers) == 10);
const _: () = assert!(size_of::<VirtqDesc>() == 16);

#[derive(Debug, Clone, Copy)]
pub struct NetInfo {
    pub pci_device: u8,
    pub mac: [u8; 6],
    pub irq_gsi: u8,
}

static NET_ISR_ADDR: AtomicU64 = AtomicU64::new(0);
static NET_IRQS: AtomicU64 = AtomicU64::new(0);
static NET_RX_PENDING: AtomicBool = AtomicBool::new(false);
static NET_IRQ_GSI: AtomicU8 = AtomicU8::new(0);
static NET_SPURIOUS_STREAK: AtomicU32 = AtomicU32::new(0);

/// Lock-free ISR handler for `virtio-net-pci` (`NET_VECTOR` = 45).
/// Reading the VirtIO PCI `ISR_CFG` byte acknowledges and deasserts INTx.
pub fn on_irq() {
    let isr_addr = NET_ISR_ADDR.load(Ordering::Acquire);
    if isr_addr != 0 {
        // SAFETY: `NET_ISR_ADDR` points to the mapped uncacheable 1-byte VirtIO ISR register.
        let isr = unsafe { ptr::read_volatile(isr_addr as *const u8) };
        if (isr & 0x1) != 0 {
            NET_SPURIOUS_STREAK.store(0, Ordering::Relaxed);
            NET_IRQS.fetch_add(1, Ordering::Relaxed);
            NET_RX_PENDING.store(true, Ordering::Release);
            return;
        }
    }
    if NET_SPURIOUS_STREAK.fetch_add(1, Ordering::Relaxed) >= 32 {
        let gsi = NET_IRQ_GSI.load(Ordering::Acquire);
        if gsi > 0 && gsi < 24 {
            crate::arch::x86_64::ioapic::mask_irq(gsi);
        }
    }
}

pub fn irq_count() -> u64 {
    NET_IRQS.load(Ordering::Relaxed)
}

struct VirtQueueState {
    notify_addr: *mut u16,
    desc_virt: *mut VirtqDesc,
    avail_virt: *mut VirtqAvail,
    used_virt: *const VirtqUsed,
    queue_size: u16,
    last_used_idx: u16,
}

struct VirtioNetDevice {
    mac: [u8; 6],
    rx: VirtQueueState,
    tx: VirtQueueState,
    rx_bufs_phys: [PhysAddr; QUEUE_SIZE],
    rx_bufs_virt: [*mut u8; QUEUE_SIZE],
    tx_buf_phys: PhysAddr,
    tx_buf_virt: *mut u8,
}

// SAFETY: `VirtioNetDevice` is only accessed while holding `VIRTIO_NET` spinlock.
unsafe impl Send for VirtioNetDevice {}

static VIRTIO_NET: SpinLock<Option<VirtioNetDevice>> = SpinLock::new(None);

fn map_mmio(phys: u64, len: u64) -> Result<u64, KernelError> {
    let page_phys = phys & !PAGE_MASK;
    let offset_in_page = phys - page_phys;
    let total = offset_in_page
        .checked_add(len.max(1))
        .ok_or(KernelError::BadAddress)?;
    let pages = ((total + PAGE_MASK) & !PAGE_MASK) / PAGE_SIZE as u64;

    let virt_base = NEXT_NET_MMIO_VIRT.fetch_add(pages * PAGE_SIZE as u64, Ordering::Relaxed);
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

fn find_caps(addr: PciAddress) -> (Option<CapLoc>, Option<CapLoc>, Option<CapLoc>, Option<CapLoc>) {
    let status = pci::read_u16(addr, 0x06);
    if (status & (1 << 4)) == 0 {
        return (None, None, None, None);
    }
    let mut common = None;
    let mut notify = None;
    let mut isr = None;
    let mut device = None;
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
                VIRTIO_PCI_CAP_ISR_CFG if isr.is_none() => {
                    isr = Some(CapLoc {
                        bar,
                        offset,
                        length,
                        notify_mult: 0,
                    });
                }
                VIRTIO_PCI_CAP_DEVICE_CFG if device.is_none() => {
                    device = Some(CapLoc {
                        bar,
                        offset,
                        length,
                        notify_mult: 0,
                    });
                }
                _ => {}
            }
        }
        cap_ptr = next_ptr;
    }
    (common, notify, isr, device)
}

fn setup_queue(
    common: *mut VirtioPciCommonCfg,
    notify_va: u64,
    notify_mult: u32,
    queue_idx: u16,
) -> Result<VirtQueueState, KernelError> {
    let ring_phys = frame::alloc_zeroed_frame()?;
    let used_phys = frame::alloc_zeroed_frame()?;
    let ring_virt = phys_to_virt(ring_phys)?.as_mut_ptr::<u8>();
    let used_virt = phys_to_virt(used_phys)?.as_mut_ptr::<VirtqUsed>();

    let desc_phys = ring_phys.as_u64();
    let avail_phys = ring_phys.as_u64() + (QUEUE_SIZE * size_of::<VirtqDesc>()) as u64;
    let desc_virt = ring_virt as *mut VirtqDesc;
    // SAFETY: `ring_virt` is a 4 KiB DMA frame; avail starts at offset 128.
    let avail_virt =
        unsafe { ring_virt.add(QUEUE_SIZE * size_of::<VirtqDesc>()) } as *mut VirtqAvail;

    // SAFETY: `common` points to mapped uncacheable VirtIO PCI MMIO registers.
    let (queue_size, q_notify_off) = unsafe {
        ptr::write_volatile(ptr::addr_of_mut!((*common).queue_select), queue_idx);
        let max_q = ptr::read_volatile(ptr::addr_of!((*common).queue_size));
        if max_q < QUEUE_SIZE as u16 {
            return Err(KernelError::IoError);
        }
        let qsize = QUEUE_SIZE as u16;
        ptr::write_volatile(ptr::addr_of_mut!((*common).queue_size), qsize);
        ptr::write_volatile(ptr::addr_of_mut!((*common).queue_desc), desc_phys);
        ptr::write_volatile(ptr::addr_of_mut!((*common).queue_driver), avail_phys);
        ptr::write_volatile(ptr::addr_of_mut!((*common).queue_device), used_phys.as_u64());
        ptr::write_volatile(ptr::addr_of_mut!((*common).queue_enable), 1);
        let off = ptr::read_volatile(ptr::addr_of!((*common).queue_notify_off));
        (qsize, off)
    };

    let notify_addr = (notify_va + u64::from(q_notify_off) * u64::from(notify_mult)) as *mut u16;

    Ok(VirtQueueState {
        notify_addr,
        desc_virt,
        avail_virt,
        used_virt,
        queue_size,
        last_used_idx: 0,
    })
}

impl VirtioNetDevice {
    fn post_rx_buffer(&mut self, slot: usize) {
        if slot >= QUEUE_SIZE {
            return;
        }
        // SAFETY: RX descriptor and DMA frame are owned by `self` under lock.
        unsafe {
            ptr::write_volatile(
                self.rx.desc_virt.add(slot),
                VirtqDesc {
                    addr: self.rx_bufs_phys[slot].as_u64(),
                    len: (size_of::<VirtioNetHdr>() + MAX_ETH_FRAME) as u32,
                    flags: VIRTQ_DESC_F_WRITE,
                    next: 0,
                },
            );
            let avail_idx = ptr::read_volatile(ptr::addr_of!((*self.rx.avail_virt).idx));
            let ring_slot = (avail_idx % self.rx.queue_size) as usize;
            ptr::write_volatile(
                ptr::addr_of_mut!((*self.rx.avail_virt).ring[ring_slot]),
                slot as u16,
            );
            fence(Ordering::SeqCst);
            ptr::write_volatile(
                ptr::addr_of_mut!((*self.rx.avail_virt).idx),
                avail_idx.wrapping_add(1),
            );
            fence(Ordering::SeqCst);
            ptr::write_volatile(self.rx.notify_addr, 0);
        }
    }

    fn send_frame(&mut self, eth_frame: &[u8]) -> Result<(), KernelError> {
        if eth_frame.is_empty() || eth_frame.len() > MAX_ETH_FRAME {
            return Err(KernelError::InvalidArgument);
        }
        let hdr_len = size_of::<VirtioNetHdr>();
        let total_len = hdr_len + eth_frame.len();

        // SAFETY: `tx_buf_virt` is a 4 KiB DMA frame owned exclusively by `self`.
        unsafe {
            ptr::write_bytes(self.tx_buf_virt, 0, hdr_len);
            ptr::copy_nonoverlapping(
                eth_frame.as_ptr(),
                self.tx_buf_virt.add(hdr_len),
                eth_frame.len(),
            );

            ptr::write_volatile(
                self.tx.desc_virt.add(0),
                VirtqDesc {
                    addr: self.tx_buf_phys.as_u64(),
                    len: total_len as u32,
                    flags: 0,
                    next: 0,
                },
            );

            let avail_idx = ptr::read_volatile(ptr::addr_of!((*self.tx.avail_virt).idx));
            let ring_slot = (avail_idx % self.tx.queue_size) as usize;
            ptr::write_volatile(ptr::addr_of_mut!((*self.tx.avail_virt).ring[ring_slot]), 0);
            fence(Ordering::SeqCst);
            ptr::write_volatile(
                ptr::addr_of_mut!((*self.tx.avail_virt).idx),
                avail_idx.wrapping_add(1),
            );
            fence(Ordering::SeqCst);
            ptr::write_volatile(self.tx.notify_addr, 1);

            for _ in 0..5_000_000u32 {
                let used_idx = ptr::read_volatile(ptr::addr_of!((*self.tx.used_virt).idx));
                if used_idx != self.tx.last_used_idx {
                    self.tx.last_used_idx = used_idx;
                    fence(Ordering::SeqCst);
                    return Ok(());
                }
                core::hint::spin_loop();
            }
        }

        Err(KernelError::IoError)
    }

    fn poll_frame(&mut self, out: &mut [u8]) -> Result<Option<usize>, KernelError> {
        // SAFETY: `used_virt` and `rx_bufs_virt` are valid DMA frames owned by `self`.
        unsafe {
            fence(Ordering::SeqCst);
            let used_idx = ptr::read_volatile(ptr::addr_of!((*self.rx.used_virt).idx));
            if used_idx == self.rx.last_used_idx {
                return Ok(None);
            }

            let ring_slot = (self.rx.last_used_idx % self.rx.queue_size) as usize;
            let elem = ptr::read_volatile(ptr::addr_of!((*self.rx.used_virt).ring[ring_slot]));
            self.rx.last_used_idx = self.rx.last_used_idx.wrapping_add(1);

            let desc_id = elem.id as usize;
            let total_len = elem.len as usize;
            let hdr_len = size_of::<VirtioNetHdr>();

            let copied = if desc_id < QUEUE_SIZE && total_len > hdr_len {
                let payload_len = (total_len - hdr_len).min(out.len()).min(MAX_ETH_FRAME);
                ptr::copy_nonoverlapping(
                    self.rx_bufs_virt[desc_id].add(hdr_len),
                    out.as_mut_ptr(),
                    payload_len,
                );
                Some(payload_len)
            } else {
                None
            };

            if desc_id < QUEUE_SIZE {
                self.post_rx_buffer(desc_id);
            }

            Ok(copied)
        }
    }
}

/// Discovers and initializes `virtio-net-pci` (VirtIO 1.0 Modern PCI).
pub fn init() -> Result<NetInfo, KernelError> {
    let dev = pci::find_device(VIRTIO_VENDOR_ID, &VIRTIO_NET_DEVICE_IDS)
        .ok_or(KernelError::NotFound)?;
    pci::enable_bus_master(dev.addr);
    // Clear PCI Command bit 10 (Interrupt Disable) so INTx reaches the IOAPIC.
    let cmd = pci::read_u32(dev.addr, 0x04);
    if (cmd & (1 << 10)) != 0 {
        pci::write_u32(dev.addr, 0x04, cmd & !(1 << 10));
    }

    let (common_cap, notify_cap, isr_cap, device_cap) = find_caps(dev.addr);
    let common_cap = common_cap.ok_or(KernelError::NotSupported)?;
    let notify_cap = notify_cap.ok_or(KernelError::NotSupported)?;
    let device_cap = device_cap.ok_or(KernelError::NotSupported)?;

    let common_bar = pci::read_mmio_bar(dev.addr, common_cap.bar).ok_or(KernelError::IoError)?;
    let notify_bar = pci::read_mmio_bar(dev.addr, notify_cap.bar).ok_or(KernelError::IoError)?;
    let device_bar = pci::read_mmio_bar(dev.addr, device_cap.bar).ok_or(KernelError::IoError)?;

    let common_va = map_mmio(
        common_bar + u64::from(common_cap.offset),
        u64::from(common_cap.length),
    )?;
    let notify_va = map_mmio(
        notify_bar + u64::from(notify_cap.offset),
        u64::from(notify_cap.length),
    )?;
    let device_va = map_mmio(
        device_bar + u64::from(device_cap.offset),
        u64::from(device_cap.length),
    )?;
    if let Some(ic) = isr_cap {
        if let Some(isr_bar) = pci::read_mmio_bar(dev.addr, ic.bar) {
            if let Ok(va) = map_mmio(isr_bar + u64::from(ic.offset), u64::from(ic.length).max(1)) {
                NET_ISR_ADDR.store(va, Ordering::Release);
            }
        }
    }

    let common = common_va as *mut VirtioPciCommonCfg;

    let has_mac = {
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

            ptr::write_volatile(ptr::addr_of_mut!((*common).device_feature_select), 0);
            let dev_feat0 = ptr::read_volatile(ptr::addr_of!((*common).device_feature));
            let drv_feat0 = dev_feat0 & VIRTIO_NET_F_MAC;

            ptr::write_volatile(ptr::addr_of_mut!((*common).driver_feature_select), 0);
            ptr::write_volatile(ptr::addr_of_mut!((*common).driver_feature), drv_feat0);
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
            (drv_feat0 & VIRTIO_NET_F_MAC) != 0
        }
    };

    let mut mac = [0x52, 0x54, 0x00, 0x12, 0x34, 0x56];
    if has_mac {
        let dev_cfg = device_va as *const u8;
        // SAFETY: `device_va` maps the VirtIO-net device config where bytes 0..6 are MAC.
        unsafe {
            for (i, slot) in mac.iter_mut().enumerate() {
                *slot = ptr::read_volatile(dev_cfg.add(i));
            }
        }
    }

    let rx = setup_queue(common, notify_va, notify_cap.notify_mult, 0)?;
    let tx = setup_queue(common, notify_va, notify_cap.notify_mult, 1)?;

    // SAFETY: All queues are configured; set DRIVER_OK to activate the device.
    unsafe {
        ptr::write_volatile(
            ptr::addr_of_mut!((*common).device_status),
            STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_FEATURES_OK | STATUS_DRIVER_OK,
        );
    }

    let mut rx_bufs_phys = [PhysAddr(0); QUEUE_SIZE];
    let mut rx_bufs_virt = [ptr::null_mut(); QUEUE_SIZE];
    for i in 0..QUEUE_SIZE {
        let p = frame::alloc_zeroed_frame()?;
        rx_bufs_phys[i] = p;
        rx_bufs_virt[i] = phys_to_virt(p)?.as_mut_ptr::<u8>();
    }
    let tx_buf_phys = frame::alloc_zeroed_frame()?;
    let tx_buf_virt = phys_to_virt(tx_buf_phys)?.as_mut_ptr::<u8>();

    let mut net = VirtioNetDevice {
        mac,
        rx,
        tx,
        rx_bufs_phys,
        rx_bufs_virt,
        tx_buf_phys,
        tx_buf_virt,
    };

    // Pre-post all RX buffers so the device can receive Ethernet frames immediately.
    for i in 0..QUEUE_SIZE {
        net.post_rx_buffer(i);
    }

    let irq_line = pci::read_u8(dev.addr, 0x3C);
    if irq_line > 0 && irq_line < 24 && NET_ISR_ADDR.load(Ordering::Acquire) != 0 {
        NET_IRQ_GSI.store(irq_line, Ordering::Release);
        crate::arch::x86_64::ioapic::route_irq_level_low(
            irq_line,
            crate::arch::x86_64::idt::NET_VECTOR,
            crate::arch::x86_64::apic::current_lapic_id(),
        );
    }

    *VIRTIO_NET.lock_irqsave() = Some(net);

    Ok(NetInfo {
        pci_device: dev.addr.device,
        mac,
        irq_gsi: irq_line,
    })
}

/// Returns the device MAC address if `virtio-net-pci` is initialized.
pub fn mac_address() -> Option<[u8; 6]> {
    VIRTIO_NET.lock_irqsave().as_ref().map(|n| n.mac)
}

/// Transmits a raw Ethernet II frame.
pub fn send_frame(eth_frame: &[u8]) -> Result<(), KernelError> {
    let mut guard = VIRTIO_NET.lock_irqsave();
    let net = guard.as_mut().ok_or(KernelError::NotFound)?;
    net.send_frame(eth_frame)
}

/// Polls for one received Ethernet II frame (non-blocking).
pub fn poll_frame(out: &mut [u8]) -> Result<Option<usize>, KernelError> {
    let mut guard = VIRTIO_NET.lock_irqsave();
    let net = guard.as_mut().ok_or(KernelError::NotFound)?;
    net.poll_frame(out)
}
