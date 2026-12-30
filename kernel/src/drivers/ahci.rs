use alloc::vec::Vec;
use core::mem::{offset_of, size_of};
use core::ptr;
use core::sync::atomic::{AtomicU64, Ordering, fence};

use crate::drivers::pci;
use crate::error::KernelError;
use crate::mm::paging::{self, PageFlags};
use crate::mm::{PAGE_MASK, PAGE_SIZE, PhysAddr, VirtAddr, frame, phys_to_virt};
use crate::sync::spinlock::SpinLock;

pub const SECTOR_SIZE: usize = 512;

const AHCI_MMIO_BASE: u64 = 0xFFFF_A600_0000_0000;
static NEXT_AHCI_MMIO_VIRT: AtomicU64 = AtomicU64::new(AHCI_MMIO_BASE);

// HBA Global Register offsets
const HBA_REG_GHC: usize = 0x04;
const HBA_REG_PI: usize = 0x0C;
const HBA_GHC_AE: u32 = 1 << 31;

// Port register offsets (base = abar + 0x100 + port * 0x80)
const PORT_REG_BASE: usize = 0x100;
const PORT_REG_STRIDE: usize = 0x80;
const PORT_CLB: usize = 0x00;
const PORT_CLBU: usize = 0x04;
const PORT_FB: usize = 0x08;
const PORT_FBU: usize = 0x0C;
const PORT_IS: usize = 0x10;
const PORT_IE: usize = 0x14;
const PORT_CMD: usize = 0x18;
const PORT_TFD: usize = 0x20;
const PORT_SIG: usize = 0x24;
const PORT_SSTS: usize = 0x28;
const PORT_SERR: usize = 0x30;
const PORT_CI: usize = 0x38;

const HBA_PXCMD_ST: u32 = 1 << 0;
const HBA_PXCMD_FRE: u32 = 1 << 4;
const HBA_PXCMD_FR: u32 = 1 << 14;
const HBA_PXCMD_CR: u32 = 1 << 15;

const HBA_PXIS_TFES: u32 = 1 << 30;
const HBA_PXTFD_ERR: u32 = 1 << 0;
const HBA_PXTFD_DRQ: u32 = 1 << 3;
const HBA_PXTFD_BSY: u32 = 1 << 7;

const SATA_SIG_ATA: u32 = 0x0000_0101;
const SSTS_DET_PRESENT: u32 = 3;
const SSTS_IPM_ACTIVE: u32 = 1;

const FIS_TYPE_REG_H2D: u8 = 0x27;
const ATA_CMD_READ_DMA_EX: u8 = 0x25;
const ATA_CMD_WRITE_DMA_EX: u8 = 0x35;
const ATA_CMD_IDENTIFY: u8 = 0xEC;

const MAX_SECTORS_PER_CMD: usize = PAGE_SIZE / SECTOR_SIZE; // 8 sectors = 4 KiB
const CMD_SPIN_LIMIT: usize = 20_000_000;

#[repr(C)]
#[derive(Clone, Copy)]
struct HbaCmdHeader {
    flags: u16, // CFL (bits 0..4), A (5), W (6), P (7), R (8), B (9), C (10), PMP (12..15)
    prdtl: u16,
    prdbc: u32,
    ctba: u32,
    ctbau: u32,
    rsv: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct HbaPrdtEntry {
    dba: u32,
    dbau: u32,
    rsv0: u32,
    dbc: u32, // byte count minus 1 (bits 0..21), bit 31 = interrupt on completion
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FisRegH2d {
    fis_type: u8,
    pmport_c: u8, // bit 7 = command (1) / control (0)
    command: u8,
    featurel: u8,
    lba0: u8,
    lba1: u8,
    lba2: u8,
    device: u8,
    lba3: u8,
    lba4: u8,
    lba5: u8,
    featureh: u8,
    countl: u8,
    counth: u8,
    icc: u8,
    control: u8,
    rsv1: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct HbaCmdTable {
    cfis: [u8; 64],
    acmd: [u8; 16],
    rsv: [u8; 48],
    prdt: [HbaPrdtEntry; 1],
}

const _: () = assert!(size_of::<HbaCmdHeader>() == 32);
const _: () = assert!(size_of::<HbaPrdtEntry>() == 16);
const _: () = assert!(size_of::<FisRegH2d>() == 20);
const _: () = assert!(offset_of!(HbaCmdTable, prdt) == 0x80);

#[derive(Debug, Clone, Copy)]
pub struct AhciDriveInfo {
    pub pci_device: u8,
    pub port: u8,
    pub sector_count: u64,
}

struct AhciPort {
    port_va: usize,
    clb_virt: *mut u8,
    ctba_phys: PhysAddr,
    ctba_virt: *mut u8,
    dma_phys: PhysAddr,
    dma_virt: *mut u8,
    sector_count: u64,
}

// SAFETY: `AhciPort` is only accessed while holding the `AHCI_DRIVES` spinlock.
unsafe impl Send for AhciPort {}

static AHCI_DRIVES: SpinLock<Vec<AhciPort>> = SpinLock::new(Vec::new());

fn map_mmio(phys: u64, len: u64) -> Result<u64, KernelError> {
    let page_phys = phys & !PAGE_MASK;
    let offset = phys - page_phys;
    let total = offset
        .checked_add(len.max(1))
        .ok_or(KernelError::BadAddress)?;
    let pages = ((total + PAGE_MASK) & !PAGE_MASK) / PAGE_SIZE as u64;
    let virt_base = NEXT_AHCI_MMIO_VIRT.fetch_add(pages * PAGE_SIZE as u64, Ordering::Relaxed);
    let flags = PageFlags::PRESENT
        | PageFlags::WRITABLE
        | PageFlags::WRITE_THROUGH
        | PageFlags::NO_CACHE
        | PageFlags::NO_EXECUTE;
    for i in 0..pages {
        let va = VirtAddr(virt_base + i * PAGE_SIZE as u64);
        let pa = PhysAddr(page_phys + i * PAGE_SIZE as u64);
        paging::map_page(va, pa, flags).map_err(|_| KernelError::IoError)?;
    }
    Ok(virt_base + offset)
}

#[inline]
fn mmio_read(base: usize, offset: usize) -> u32 {
    // SAFETY: Caller ensures `base + offset` lies inside the mapped AHCI BAR5 MMIO region.
    unsafe { ptr::read_volatile((base + offset) as *const u32) }
}

#[inline]
fn mmio_write(base: usize, offset: usize, val: u32) {
    // SAFETY: Caller ensures `base + offset` lies inside the mapped AHCI BAR5 MMIO region.
    unsafe { ptr::write_volatile((base + offset) as *mut u32, val) }
}

fn stop_port(port_va: usize) -> Result<(), KernelError> {
    let mut cmd = mmio_read(port_va, PORT_CMD);
    cmd &= !HBA_PXCMD_ST;
    cmd &= !HBA_PXCMD_FRE;
    mmio_write(port_va, PORT_CMD, cmd);
    for _ in 0..1_000_000 {
        let cur = mmio_read(port_va, PORT_CMD);
        if (cur & (HBA_PXCMD_FR | HBA_PXCMD_CR)) == 0 {
            return Ok(());
        }
        core::hint::spin_loop();
    }
    Err(KernelError::TimedOut)
}

fn start_port(port_va: usize) -> Result<(), KernelError> {
    for _ in 0..1_000_000 {
        if (mmio_read(port_va, PORT_CMD) & HBA_PXCMD_CR) == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    let mut cmd = mmio_read(port_va, PORT_CMD);
    cmd |= HBA_PXCMD_FRE;
    mmio_write(port_va, PORT_CMD, cmd);

    // Wait for BSY/DRQ to clear before asserting ST.
    for _ in 0..1_000_000 {
        if (mmio_read(port_va, PORT_TFD) & (HBA_PXTFD_BSY | HBA_PXTFD_DRQ)) == 0 {
            break;
        }
        core::hint::spin_loop();
    }

    cmd |= HBA_PXCMD_ST;
    mmio_write(port_va, PORT_CMD, cmd);
    Ok(())
}

impl AhciPort {
    fn issue_cmd(
        &mut self,
        ata_cmd: u8,
        lba: u64,
        sector_count: u16,
        is_write: bool,
        byte_len: usize,
    ) -> Result<(), KernelError> {
        if byte_len == 0 || byte_len > PAGE_SIZE {
            return Err(KernelError::InvalidArgument);
        }

        // Wait until port is not busy.
        for _ in 0..CMD_SPIN_LIMIT {
            if (mmio_read(self.port_va, PORT_TFD) & (HBA_PXTFD_BSY | HBA_PXTFD_DRQ)) == 0
                && (mmio_read(self.port_va, PORT_CI) & 1) == 0
            {
                break;
            }
            core::hint::spin_loop();
        }
        if (mmio_read(self.port_va, PORT_CI) & 1) != 0 {
            return Err(KernelError::Busy);
        }

        // Clear pending interrupt status bits.
        mmio_write(self.port_va, PORT_IS, u32::MAX);

        let fis = FisRegH2d {
            fis_type: FIS_TYPE_REG_H2D,
            pmport_c: 1 << 7,
            command: ata_cmd,
            featurel: 0,
            lba0: (lba & 0xFF) as u8,
            lba1: ((lba >> 8) & 0xFF) as u8,
            lba2: ((lba >> 16) & 0xFF) as u8,
            device: if ata_cmd == ATA_CMD_IDENTIFY {
                0
            } else {
                1 << 6 // LBA mode
            },
            lba3: ((lba >> 24) & 0xFF) as u8,
            lba4: ((lba >> 32) & 0xFF) as u8,
            lba5: ((lba >> 40) & 0xFF) as u8,
            featureh: 0,
            countl: (sector_count & 0xFF) as u8,
            counth: ((sector_count >> 8) & 0xFF) as u8,
            icc: 0,
            control: 0,
            rsv1: [0; 4],
        };

        // SAFETY: `ctba_virt` and `clb_virt` are dedicated zeroed 4 KiB DMA pages owned by `self`.
        unsafe {
            ptr::write_bytes(self.ctba_virt, 0, size_of::<HbaCmdTable>());
            let tbl = self.ctba_virt as *mut HbaCmdTable;
            ptr::copy_nonoverlapping(
                (&fis as *const FisRegH2d) as *const u8,
                (*tbl).cfis.as_mut_ptr(),
                size_of::<FisRegH2d>(),
            );
            (*tbl).prdt[0] = HbaPrdtEntry {
                dba: (self.dma_phys.as_u64() & 0xFFFF_FFFF) as u32,
                dbau: (self.dma_phys.as_u64() >> 32) as u32,
                rsv0: 0,
                dbc: ((byte_len - 1) as u32) | 0,
            };

            let cfl = (size_of::<FisRegH2d>() / 4) as u16;
            let write_flag = if is_write { 1u16 << 6 } else { 0 };
            let hdr = HbaCmdHeader {
                flags: cfl | write_flag,
                prdtl: 1,
                prdbc: 0,
                ctba: (self.ctba_phys.as_u64() & 0xFFFF_FFFF) as u32,
                ctbau: (self.ctba_phys.as_u64() >> 32) as u32,
                rsv: [0; 4],
            };
            ptr::write_volatile(self.clb_virt as *mut HbaCmdHeader, hdr);
        }

        fence(Ordering::SeqCst);
        mmio_write(self.port_va, PORT_CI, 1);

        for _ in 0..CMD_SPIN_LIMIT {
            let is = mmio_read(self.port_va, PORT_IS);
            if (is & HBA_PXIS_TFES) != 0 {
                return Err(KernelError::IoError);
            }
            if (mmio_read(self.port_va, PORT_CI) & 1) == 0 {
                let tfd = mmio_read(self.port_va, PORT_TFD);
                if (tfd & HBA_PXTFD_ERR) != 0 {
                    return Err(KernelError::IoError);
                }
                fence(Ordering::SeqCst);
                return Ok(());
            }
            core::hint::spin_loop();
        }
        Err(KernelError::TimedOut)
    }
}

/// Discovers AHCI SATA controllers (`class=0x01, subclass=0x06, prog_if=0x01`)
/// and initializes all attached ATA drives.
pub fn init_all() -> Result<Vec<AhciDriveInfo>, KernelError> {
    let devs = pci::find_all_by_class(0x01, 0x06, Some(0x01));
    if devs.is_empty() {
        return Err(KernelError::NotFound);
    }

    let mut infos = Vec::new();
    let mut ports = Vec::new();

    for dev in devs {
        pci::enable_bus_master(dev.addr);
        let Some(abar_phys) = pci::read_mmio_bar(dev.addr, 5) else {
            continue;
        };
        if abar_phys == 0 {
            continue;
        }
        let Ok(abar_va_u64) = map_mmio(abar_phys, 0x2000) else {
            continue;
        };
        let abar_va = abar_va_u64 as usize;

        let ghc = mmio_read(abar_va, HBA_REG_GHC);
        mmio_write(abar_va, HBA_REG_GHC, ghc | HBA_GHC_AE);

        let pi = mmio_read(abar_va, HBA_REG_PI);
        for port_idx in 0u8..32 {
            if (pi & (1u32 << port_idx)) == 0 {
                continue;
            }
            let port_va = abar_va + PORT_REG_BASE + usize::from(port_idx) * PORT_REG_STRIDE;
            let ssts = mmio_read(port_va, PORT_SSTS);
            let det = ssts & 0x0F;
            let ipm = (ssts >> 8) & 0x0F;
            if det != SSTS_DET_PRESENT || ipm != SSTS_IPM_ACTIVE {
                continue;
            }
            let sig = mmio_read(port_va, PORT_SIG);
            if sig != SATA_SIG_ATA {
                continue;
            }

            if stop_port(port_va).is_err() {
                continue;
            }

            let Ok(clb_phys) = frame::alloc_zeroed_frame() else {
                continue;
            };
            let Ok(fb_phys) = frame::alloc_zeroed_frame() else {
                continue;
            };
            let Ok(ctba_phys) = frame::alloc_zeroed_frame() else {
                continue;
            };
            let Ok(dma_phys) = frame::alloc_zeroed_frame() else {
                continue;
            };
            let Ok(clb_va) = phys_to_virt(clb_phys) else {
                continue;
            };
            let Ok(ctba_va) = phys_to_virt(ctba_phys) else {
                continue;
            };
            let Ok(dma_va) = phys_to_virt(dma_phys) else {
                continue;
            };

            mmio_write(port_va, PORT_CLB, (clb_phys.as_u64() & 0xFFFF_FFFF) as u32);
            mmio_write(port_va, PORT_CLBU, (clb_phys.as_u64() >> 32) as u32);
            mmio_write(port_va, PORT_FB, (fb_phys.as_u64() & 0xFFFF_FFFF) as u32);
            mmio_write(port_va, PORT_FBU, (fb_phys.as_u64() >> 32) as u32);
            mmio_write(port_va, PORT_IE, 0);
            mmio_write(port_va, PORT_SERR, u32::MAX);
            mmio_write(port_va, PORT_IS, u32::MAX);

            if start_port(port_va).is_err() {
                continue;
            }

            let mut port = AhciPort {
                port_va,
                clb_virt: clb_va.as_u64() as *mut u8,
                ctba_phys,
                ctba_virt: ctba_va.as_u64() as *mut u8,
                dma_phys,
                dma_virt: dma_va.as_u64() as *mut u8,
                sector_count: 0,
            };

            if port
                .issue_cmd(ATA_CMD_IDENTIFY, 0, 1, false, SECTOR_SIZE)
                .is_err()
            {
                continue;
            }

            // SAFETY: `dma_virt` holds the 512-byte IDENTIFY DEVICE response.
            let sector_count = unsafe {
                let words = port.dma_virt as *const u16;
                let lba48 = (u64::from(ptr::read_unaligned(words.add(100))))
                    | (u64::from(ptr::read_unaligned(words.add(101))) << 16)
                    | (u64::from(ptr::read_unaligned(words.add(102))) << 32)
                    | (u64::from(ptr::read_unaligned(words.add(103))) << 48);
                if lba48 > 0 {
                    lba48
                } else {
                    (u64::from(ptr::read_unaligned(words.add(60))))
                        | (u64::from(ptr::read_unaligned(words.add(61))) << 16)
                }
            };
            if sector_count == 0 {
                continue;
            }
            port.sector_count = sector_count;
            infos.push(AhciDriveInfo {
                pci_device: dev.addr.device,
                port: port_idx,
                sector_count,
            });
            ports.push(port);
        }
    }

    if ports.is_empty() {
        return Err(KernelError::NotFound);
    }

    *AHCI_DRIVES.lock_irqsave() = ports;
    Ok(infos)
}

#[allow(dead_code)]
pub fn device_count() -> usize {
    AHCI_DRIVES.lock_irqsave().len()
}

pub fn read_sectors_dev(
    dev_idx: usize,
    start_sector: u64,
    buf: &mut [u8],
) -> Result<(), KernelError> {
    if buf.is_empty() || buf.len() % SECTOR_SIZE != 0 {
        return Err(KernelError::InvalidArgument);
    }
    let mut guard = AHCI_DRIVES.lock_irqsave();
    let port = guard.get_mut(dev_idx).ok_or(KernelError::NotFound)?;

    let mut lba = start_sector;
    let mut offset = 0usize;
    let total_sectors = buf.len() / SECTOR_SIZE;
    let mut remaining = total_sectors;

    while remaining > 0 {
        let count = remaining.min(MAX_SECTORS_PER_CMD);
        let bytes = count * SECTOR_SIZE;
        port.issue_cmd(ATA_CMD_READ_DMA_EX, lba, count as u16, false, bytes)?;
        // SAFETY: `dma_virt` holds `bytes` freshly transferred by the HBA.
        unsafe {
            ptr::copy_nonoverlapping(port.dma_virt, buf[offset..offset + bytes].as_mut_ptr(), bytes);
        }
        lba = lba.saturating_add(count as u64);
        offset += bytes;
        remaining -= count;
    }
    Ok(())
}

pub fn write_sectors_dev(
    dev_idx: usize,
    start_sector: u64,
    buf: &[u8],
) -> Result<(), KernelError> {
    if buf.is_empty() || buf.len() % SECTOR_SIZE != 0 {
        return Err(KernelError::InvalidArgument);
    }
    let mut guard = AHCI_DRIVES.lock_irqsave();
    let port = guard.get_mut(dev_idx).ok_or(KernelError::NotFound)?;

    let mut lba = start_sector;
    let mut offset = 0usize;
    let total_sectors = buf.len() / SECTOR_SIZE;
    let mut remaining = total_sectors;

    while remaining > 0 {
        let count = remaining.min(MAX_SECTORS_PER_CMD);
        let bytes = count * SECTOR_SIZE;
        // SAFETY: `dma_virt` is a valid 4 KiB DMA buffer and `bytes <= PAGE_SIZE`.
        unsafe {
            ptr::copy_nonoverlapping(buf[offset..offset + bytes].as_ptr(), port.dma_virt, bytes);
        }
        port.issue_cmd(ATA_CMD_WRITE_DMA_EX, lba, count as u16, true, bytes)?;
        lba = lba.saturating_add(count as u64);
        offset += bytes;
        remaining -= count;
    }
    Ok(())
}
