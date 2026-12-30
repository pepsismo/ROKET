use core::mem::{offset_of, size_of};
use core::ptr;
use core::sync::atomic::{AtomicU64, Ordering, fence};

use crate::drivers::pci::{self, PciAddress};
use crate::error::KernelError;
use crate::mm::paging::{self, PageFlags};
use crate::mm::{PAGE_MASK, PAGE_SIZE, PhysAddr, VirtAddr, frame, phys_to_virt};
use crate::sync::spinlock::SpinLock;

pub const SECTOR_SIZE: usize = 512;

const VIRTIO_VENDOR_ID: u16 = 0x1AF4;
const VIRTIO_BLK_DEVICE_IDS: [u16; 2] = [0x1001, 0x1042];

const PCI_CAP_ID_VENDOR: u8 = 0x09;
const VIRTIO_PCI_CAP_COMMON_CFG: u8 = 1;
const VIRTIO_PCI_CAP_NOTIFY_CFG: u8 = 2;
const VIRTIO_PCI_CAP_DEVICE_CFG: u8 = 4;

const STATUS_ACKNOWLEDGE: u8 = 1;
const STATUS_DRIVER: u8 = 2;
const STATUS_DRIVER_OK: u8 = 4;
const STATUS_FEATURES_OK: u8 = 8;

const VIRTQ_DESC_F_NEXT: u16 = 1;
const VIRTQ_DESC_F_WRITE: u16 = 2;

const VIRTIO_BLK_T_IN: u32 = 0;
const VIRTIO_BLK_T_OUT: u32 = 1;
const QUEUE_SIZE: usize = 16;

const VIRTIO_MMIO_BASE: u64 = 0xFFFF_A100_0000_0000;
static NEXT_MMIO_VIRT: AtomicU64 = AtomicU64::new(VIRTIO_MMIO_BASE);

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
struct VirtioBlkReqHeader {
    req_type: u32,
    reserved: u32,
    sector: u64,
}

const _: () = assert!(size_of::<VirtioPciCommonCfg>() == 56);
const _: () = assert!(offset_of!(VirtioPciCommonCfg, device_status) == 0x14);
const _: () = assert!(offset_of!(VirtioPciCommonCfg, queue_desc) == 0x20);
const _: () = assert!(offset_of!(VirtioPciCommonCfg, queue_driver) == 0x28);
const _: () = assert!(offset_of!(VirtioPciCommonCfg, queue_device) == 0x30);
const _: () = assert!(size_of::<VirtqDesc>() == 16);
const _: () = assert!(size_of::<VirtqUsedElem>() == 8);
const _: () = assert!(size_of::<VirtioBlkReqHeader>() == 16);

#[derive(Debug, Clone, Copy)]
pub struct BlockDeviceInfo {
    pub sector_count: u64,
    pub pci_device: u8,
}

struct VirtioBlkDevice {
    notify_addr: *mut u16,
    desc_virt: *mut VirtqDesc,
    avail_virt: *mut VirtqAvail,
    used_virt: *const VirtqUsed,
    req_phys: PhysAddr,
    req_virt: *mut u8,
    data_phys: PhysAddr,
    data_virt: *mut u8,
    queue_size: u16,
    last_used_idx: u16,
    sector_count: u64,
}

// SAFETY: `VirtioBlkDevice` is only accessed through `VIRTIO_BLK` spinlock.
unsafe impl Send for VirtioBlkDevice {}

const MAX_BLK_DEVS: usize = 4;
const NONE_BLK: Option<VirtioBlkDevice> = None;
static VIRTIO_BLKS: SpinLock<[Option<VirtioBlkDevice>; MAX_BLK_DEVS]> =
    SpinLock::new([NONE_BLK; MAX_BLK_DEVS]);

fn map_mmio(phys: u64, len: u64) -> Result<u64, KernelError> {
    let page_phys = phys & !PAGE_MASK;
    let offset_in_page = phys - page_phys;
    let total = offset_in_page
        .checked_add(len.max(1))
        .ok_or(KernelError::BadAddress)?;
    let pages = ((total + PAGE_MASK) & !PAGE_MASK) / PAGE_SIZE as u64;

    let virt_base = NEXT_MMIO_VIRT.fetch_add(pages * PAGE_SIZE as u64, Ordering::Relaxed);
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

struct VirtioCapLoc {
    bar: u8,
    offset: u32,
    length: u32,
    notify_mult: u32,
}

fn find_virtio_caps(
    addr: PciAddress,
) -> (
    Option<VirtioCapLoc>,
    Option<VirtioCapLoc>,
    Option<VirtioCapLoc>,
) {
    let status = pci::read_u16(addr, 0x06);
    if (status & (1 << 4)) == 0 {
        return (None, None, None);
    }

    let mut common = None;
    let mut notify = None;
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
                    common = Some(VirtioCapLoc {
                        bar,
                        offset,
                        length,
                        notify_mult: 0,
                    });
                }
                VIRTIO_PCI_CAP_NOTIFY_CFG if notify.is_none() => {
                    let notify_mult = pci::read_u32(addr, cap_ptr + 16);
                    notify = Some(VirtioCapLoc {
                        bar,
                        offset,
                        length,
                        notify_mult,
                    });
                }
                VIRTIO_PCI_CAP_DEVICE_CFG if device.is_none() => {
                    device = Some(VirtioCapLoc {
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

    (common, notify, device)
}

fn init_one(dev: pci::PciDevice) -> Result<(VirtioBlkDevice, BlockDeviceInfo), KernelError> {
    pci::enable_bus_master(dev.addr);

    let (common_cap, notify_cap, device_cap) = find_virtio_caps(dev.addr);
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

    let common = common_va as *mut VirtioPciCommonCfg;

    // Allocate DMA frames for Virtqueue 0 and request/bounce buffers.
    let ring_phys = frame::alloc_zeroed_frame()?;
    let used_phys = frame::alloc_zeroed_frame()?;
    let req_phys = frame::alloc_zeroed_frame()?;
    let data_phys = frame::alloc_zeroed_frame()?;

    let ring_virt = phys_to_virt(ring_phys)?.as_mut_ptr::<u8>();
    let used_virt = phys_to_virt(used_phys)?.as_mut_ptr::<VirtqUsed>();
    let req_virt = phys_to_virt(req_phys)?.as_mut_ptr::<u8>();
    let data_virt = phys_to_virt(data_phys)?.as_mut_ptr::<u8>();

    let desc_phys = ring_phys.as_u64();
    let avail_phys = ring_phys.as_u64() + (QUEUE_SIZE * size_of::<VirtqDesc>()) as u64;
    // SAFETY: `ring_virt` is a 4 KiB zeroed DMA frame; avail starts at offset 256.
    let desc_virt = ring_virt as *mut VirtqDesc;
    let avail_virt = unsafe { ring_virt.add(QUEUE_SIZE * size_of::<VirtqDesc>()) } as *mut VirtqAvail;

    let (queue_size, queue_notify_off, sector_count) = {
        // SAFETY: `common` and `device_va` point to mapped uncacheable VirtIO
        // PCI MMIO registers in CPL0.
        unsafe {
            // 1. Reset device
            ptr::write_volatile(ptr::addr_of_mut!((*common).device_status), 0);
            for _ in 0..10_000 {
                if ptr::read_volatile(ptr::addr_of!((*common).device_status)) == 0 {
                    break;
                }
                core::hint::spin_loop();
            }

            // 2. ACKNOWLEDGE | DRIVER
            ptr::write_volatile(
                ptr::addr_of_mut!((*common).device_status),
                STATUS_ACKNOWLEDGE | STATUS_DRIVER,
            );

            // 3. Negotiate VIRTIO_F_VERSION_1 (feature bit 32 -> word 1 bit 0)
            ptr::write_volatile(ptr::addr_of_mut!((*common).driver_feature_select), 0);
            ptr::write_volatile(ptr::addr_of_mut!((*common).driver_feature), 0);
            ptr::write_volatile(ptr::addr_of_mut!((*common).driver_feature_select), 1);
            ptr::write_volatile(ptr::addr_of_mut!((*common).driver_feature), 1);

            // 4. FEATURES_OK
            ptr::write_volatile(
                ptr::addr_of_mut!((*common).device_status),
                STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_FEATURES_OK,
            );
            let st = ptr::read_volatile(ptr::addr_of!((*common).device_status));
            if (st & STATUS_FEATURES_OK) == 0 {
                return Err(KernelError::IoError);
            }

            // 5. Configure Virtqueue 0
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

            // 6. DRIVER_OK
            ptr::write_volatile(
                ptr::addr_of_mut!((*common).device_status),
                STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_FEATURES_OK | STATUS_DRIVER_OK,
            );

            // 7. Read 64-bit sector capacity from device config offset 0
            let cap_low = ptr::read_volatile(device_va as *const u32);
            let cap_high = ptr::read_volatile((device_va + 4) as *const u32);
            let sectors = (u64::from(cap_high) << 32) | u64::from(cap_low);

            (qsize, q_notify_off, sectors)
        }
    };

    let notify_addr =
        (notify_va + u64::from(queue_notify_off) * u64::from(notify_cap.notify_mult)) as *mut u16;

    let blk = VirtioBlkDevice {
        notify_addr,
        desc_virt,
        avail_virt,
        used_virt,
        req_phys,
        req_virt,
        data_phys,
        data_virt,
        queue_size,
        last_used_idx: 0,
        sector_count,
    };
    let info = BlockDeviceInfo {
        sector_count,
        pci_device: dev.addr.device,
    };
    Ok((blk, info))
}

/// Discovers and initializes all VirtIO-blk Modern PCI devices on bus 0 (up to 4).
pub fn init_all() -> Result<alloc::vec::Vec<BlockDeviceInfo>, KernelError> {
    let found = pci::find_all_devices(VIRTIO_VENDOR_ID, &VIRTIO_BLK_DEVICE_IDS);
    if found.is_empty() {
        return Err(KernelError::NotFound);
    }
    let mut infos = alloc::vec::Vec::new();
    let mut slots = VIRTIO_BLKS.lock_irqsave();
    for (idx, pci_dev) in found.into_iter().take(MAX_BLK_DEVS).enumerate() {
        let (blk, info) = init_one(pci_dev)?;
        slots[idx] = Some(blk);
        infos.push(info);
    }
    Ok(infos)
}

/// Discovers and initializes the first VirtIO-blk Modern PCI device.
#[allow(dead_code)]
pub fn init() -> Result<BlockDeviceInfo, KernelError> {
    let infos = init_all()?;
    infos.into_iter().next().ok_or(KernelError::NotFound)
}

/// Returns the number of initialized VirtIO-blk devices.
#[allow(dead_code)]
pub fn device_count() -> usize {
    let slots = VIRTIO_BLKS.lock_irqsave();
    slots.iter().filter(|s| s.is_some()).count()
}

/// Reads `buf.len()` bytes (multiple of 512) starting at `start_sector` from device `dev_idx`.
pub fn read_sectors_dev(
    dev_idx: usize,
    start_sector: u64,
    buf: &mut [u8],
) -> Result<(), KernelError> {
    if buf.is_empty() {
        return Ok(());
    }
    if (buf.len() % SECTOR_SIZE) != 0 {
        return Err(KernelError::InvalidArgument);
    }
    if dev_idx >= MAX_BLK_DEVS {
        return Err(KernelError::NotFound);
    }

    let mut guard = VIRTIO_BLKS.lock_irqsave();
    let dev = guard[dev_idx].as_mut().ok_or(KernelError::NotFound)?;

    let total_sectors = (buf.len() / SECTOR_SIZE) as u64;
    if start_sector
        .checked_add(total_sectors)
        .is_none_or(|end| end > dev.sector_count)
    {
        return Err(KernelError::InvalidArgument);
    }

    let max_chunk_bytes = PAGE_SIZE; // 8 sectors per DMA request
    let mut offset = 0usize;

    while offset < buf.len() {
        let chunk_bytes = (buf.len() - offset).min(max_chunk_bytes);
        let cur_sector = start_sector + (offset / SECTOR_SIZE) as u64;

        // SAFETY: `dev` is exclusively locked; DMA buffers and ring pointers are
        // valid 4 KiB-aligned HHDM allocations.
        unsafe {
            let hdr = dev.req_virt as *mut VirtioBlkReqHeader;
            ptr::write_volatile(
                hdr,
                VirtioBlkReqHeader {
                    req_type: VIRTIO_BLK_T_IN,
                    reserved: 0,
                    sector: cur_sector,
                },
            );
            let status_ptr = dev.req_virt.add(64);
            ptr::write_volatile(status_ptr, 0xFF);

            ptr::write_volatile(
                dev.desc_virt.add(0),
                VirtqDesc {
                    addr: dev.req_phys.as_u64(),
                    len: size_of::<VirtioBlkReqHeader>() as u32,
                    flags: VIRTQ_DESC_F_NEXT,
                    next: 1,
                },
            );
            ptr::write_volatile(
                dev.desc_virt.add(1),
                VirtqDesc {
                    addr: dev.data_phys.as_u64(),
                    len: chunk_bytes as u32,
                    flags: VIRTQ_DESC_F_NEXT | VIRTQ_DESC_F_WRITE,
                    next: 2,
                },
            );
            ptr::write_volatile(
                dev.desc_virt.add(2),
                VirtqDesc {
                    addr: dev.req_phys.as_u64() + 64,
                    len: 1,
                    flags: VIRTQ_DESC_F_WRITE,
                    next: 0,
                },
            );

            let avail_idx = ptr::read_volatile(ptr::addr_of!((*dev.avail_virt).idx));
            let ring_slot = (avail_idx % dev.queue_size) as usize;
            ptr::write_volatile(ptr::addr_of_mut!((*dev.avail_virt).ring[ring_slot]), 0);
            fence(Ordering::SeqCst);
            ptr::write_volatile(
                ptr::addr_of_mut!((*dev.avail_virt).idx),
                avail_idx.wrapping_add(1),
            );
            fence(Ordering::SeqCst);

            // Ring doorbell for Virtqueue 0.
            ptr::write_volatile(dev.notify_addr, 0);

            // Poll Used ring until device completes the request.
            let mut completed = false;
            for _ in 0..200_000_000u32 {
                let used_idx = ptr::read_volatile(ptr::addr_of!((*dev.used_virt).idx));
                if used_idx != dev.last_used_idx {
                    dev.last_used_idx = used_idx;
                    completed = true;
                    break;
                }
                core::hint::spin_loop();
            }

            if !completed {
                return Err(KernelError::IoError);
            }

            fence(Ordering::SeqCst);
            let status = ptr::read_volatile(status_ptr);
            if status != 0 {
                return Err(KernelError::IoError);
            }

            ptr::copy_nonoverlapping(dev.data_virt, buf.as_mut_ptr().add(offset), chunk_bytes);
        }

        offset += chunk_bytes;
    }

    Ok(())
}

/// Reads `buf.len()` bytes (must be a multiple of 512 bytes) starting at `start_sector` from device 0.
pub fn read_sectors(start_sector: u64, buf: &mut [u8]) -> Result<(), KernelError> {
    read_sectors_dev(0, start_sector, buf)
}

/// Writes `buf.len()` bytes (multiple of 512) starting at `start_sector` to device `dev_idx`.
pub fn write_sectors_dev(
    dev_idx: usize,
    start_sector: u64,
    buf: &[u8],
) -> Result<(), KernelError> {
    if buf.is_empty() {
        return Ok(());
    }
    if (buf.len() % SECTOR_SIZE) != 0 {
        return Err(KernelError::InvalidArgument);
    }
    if dev_idx >= MAX_BLK_DEVS {
        return Err(KernelError::NotFound);
    }

    let mut guard = VIRTIO_BLKS.lock_irqsave();
    let dev = guard[dev_idx].as_mut().ok_or(KernelError::NotFound)?;

    let total_sectors = (buf.len() / SECTOR_SIZE) as u64;
    if start_sector
        .checked_add(total_sectors)
        .is_none_or(|end| end > dev.sector_count)
    {
        return Err(KernelError::InvalidArgument);
    }

    let max_chunk_bytes = PAGE_SIZE; // 8 sectors per DMA request
    let mut offset = 0usize;

    while offset < buf.len() {
        let chunk_bytes = (buf.len() - offset).min(max_chunk_bytes);
        let cur_sector = start_sector + (offset / SECTOR_SIZE) as u64;

        // SAFETY: `dev` is exclusively locked; DMA buffers and ring pointers are
        // valid 4 KiB-aligned HHDM allocations.
        unsafe {
            ptr::copy_nonoverlapping(buf.as_ptr().add(offset), dev.data_virt, chunk_bytes);

            let hdr = dev.req_virt as *mut VirtioBlkReqHeader;
            ptr::write_volatile(
                hdr,
                VirtioBlkReqHeader {
                    req_type: VIRTIO_BLK_T_OUT,
                    reserved: 0,
                    sector: cur_sector,
                },
            );
            let status_ptr = dev.req_virt.add(64);
            ptr::write_volatile(status_ptr, 0xFF);

            ptr::write_volatile(
                dev.desc_virt.add(0),
                VirtqDesc {
                    addr: dev.req_phys.as_u64(),
                    len: size_of::<VirtioBlkReqHeader>() as u32,
                    flags: VIRTQ_DESC_F_NEXT,
                    next: 1,
                },
            );
            ptr::write_volatile(
                dev.desc_virt.add(1),
                VirtqDesc {
                    addr: dev.data_phys.as_u64(),
                    len: chunk_bytes as u32,
                    flags: VIRTQ_DESC_F_NEXT, // Device-readable for WRITE
                    next: 2,
                },
            );
            ptr::write_volatile(
                dev.desc_virt.add(2),
                VirtqDesc {
                    addr: dev.req_phys.as_u64() + 64,
                    len: 1,
                    flags: VIRTQ_DESC_F_WRITE,
                    next: 0,
                },
            );

            let avail_idx = ptr::read_volatile(ptr::addr_of!((*dev.avail_virt).idx));
            let ring_slot = (avail_idx % dev.queue_size) as usize;
            ptr::write_volatile(ptr::addr_of_mut!((*dev.avail_virt).ring[ring_slot]), 0);
            fence(Ordering::SeqCst);
            ptr::write_volatile(
                ptr::addr_of_mut!((*dev.avail_virt).idx),
                avail_idx.wrapping_add(1),
            );
            fence(Ordering::SeqCst);

            // Ring doorbell for Virtqueue 0.
            ptr::write_volatile(dev.notify_addr, 0);

            // Poll Used ring until device completes the write.
            let mut completed = false;
            for _ in 0..200_000_000u32 {
                let used_idx = ptr::read_volatile(ptr::addr_of!((*dev.used_virt).idx));
                if used_idx != dev.last_used_idx {
                    dev.last_used_idx = used_idx;
                    completed = true;
                    break;
                }
                core::hint::spin_loop();
            }

            if !completed {
                return Err(KernelError::IoError);
            }

            fence(Ordering::SeqCst);
            let status = ptr::read_volatile(status_ptr);
            if status != 0 {
                return Err(KernelError::IoError);
            }
        }

        offset += chunk_bytes;
    }

    Ok(())
}

/// Writes `buf.len()` bytes (must be a multiple of 512 bytes) starting at `start_sector` to device 0.
pub fn write_sectors(start_sector: u64, buf: &[u8]) -> Result<(), KernelError> {
    write_sectors_dev(0, start_sector, buf)
}
