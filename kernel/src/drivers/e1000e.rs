use core::mem::size_of;
use core::ptr;
use core::sync::atomic::{AtomicU64, Ordering, fence};

use crate::drivers::pci;
use crate::error::KernelError;
use crate::mm::paging::{self, PageFlags};
use crate::mm::{PAGE_MASK, PAGE_SIZE, PhysAddr, VirtAddr, frame, phys_to_virt};
use crate::sync::spinlock::SpinLock;

pub const MAX_ETH_FRAME: usize = 1514;

const E1000_MMIO_BASE: u64 = 0xFFFF_A800_0000_0000;
static NEXT_E1000_MMIO_VIRT: AtomicU64 = AtomicU64::new(E1000_MMIO_BASE);

const INTEL_VENDOR_ID: u16 = 0x8086;
// Common Intel Gigabit NICs: 82574L (QEMU e1000e), 82579LM/V (Sandy Bridge i5-2520M),
// I217/I219, and 82540EM (QEMU e1000).
const E1000_DEVICE_IDS: [u16; 6] = [0x10D3, 0x1502, 0x1503, 0x153A, 0x153B, 0x100E];

// Register offsets
const REG_CTRL: usize = 0x0000;
const REG_STATUS: usize = 0x0008;
const REG_EERD: usize = 0x0014;
const REG_IMS: usize = 0x00D0;
const REG_IMC: usize = 0x00D8;
const REG_RCTL: usize = 0x0100;
const REG_TCTL: usize = 0x0400;
const REG_TIPG: usize = 0x0410;
const REG_RDBAL: usize = 0x2800;
const REG_RDBAH: usize = 0x2804;
const REG_RDLEN: usize = 0x2808;
const REG_RDH: usize = 0x2810;
const REG_RDT: usize = 0x2818;
const REG_TDBAL: usize = 0x3800;
const REG_TDBAH: usize = 0x3804;
const REG_TDLEN: usize = 0x3808;
const REG_TDH: usize = 0x3810;
const REG_TDT: usize = 0x3818;
const REG_MTA: usize = 0x5200;
const REG_RAL0: usize = 0x5400;
const REG_RAH0: usize = 0x5404;

const CTRL_SLU: u32 = 1 << 6;
const CTRL_RST: u32 = 1 << 26;

const RCTL_EN: u32 = 1 << 1;
const RCTL_UPE: u32 = 1 << 3;
const RCTL_MPE: u32 = 1 << 4;
const RCTL_BAM: u32 = 1 << 15;
const RCTL_SECRC: u32 = 1 << 26;

const TCTL_EN: u32 = 1 << 1;
const TCTL_PSP: u32 = 1 << 3;

const RX_DESC_COUNT: usize = 32;
const TX_DESC_COUNT: usize = 32;
const BUF_STRIDE: usize = 2048;

const RX_STATUS_DD: u8 = 1 << 0;
const RX_STATUS_EOP: u8 = 1 << 1;
const TX_CMD_EOP: u8 = 1 << 0;
const TX_CMD_IFCS: u8 = 1 << 1;
const TX_CMD_RS: u8 = 1 << 3;
const TX_STATUS_DD: u8 = 1 << 0;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RxDesc {
    addr: u64,
    length: u16,
    checksum: u16,
    status: u8,
    errors: u8,
    special: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct TxDesc {
    addr: u64,
    length: u16,
    cso: u8,
    cmd: u8,
    status: u8,
    css: u8,
    special: u16,
}

const _: () = assert!(size_of::<RxDesc>() == 16);
const _: () = assert!(size_of::<TxDesc>() == 16);

#[derive(Debug, Clone, Copy)]
pub struct E1000Info {
    pub pci_device: u8,
    pub device_id: u16,
    pub mac: [u8; 6],
    pub link_up: bool,
}

struct E1000Device {
    mmio_va: usize,
    mac: [u8; 6],
    rx_descs: *mut RxDesc,
    rx_buf_virt: [*mut u8; RX_DESC_COUNT],
    rx_cur: usize,
    tx_descs: *mut TxDesc,
    tx_buf_virt: [*mut u8; TX_DESC_COUNT],
    tx_cur: usize,
}

// SAFETY: `E1000Device` is only accessed while holding the `E1000E` spinlock.
unsafe impl Send for E1000Device {}

static E1000E: SpinLock<Option<E1000Device>> = SpinLock::new(None);

fn map_mmio(phys: u64, len: u64) -> Result<usize, KernelError> {
    let page_phys = phys & !PAGE_MASK;
    let offset = phys - page_phys;
    let total = offset
        .checked_add(len.max(1))
        .ok_or(KernelError::BadAddress)?;
    let pages = ((total + PAGE_MASK) & !PAGE_MASK) / PAGE_SIZE as u64;
    let virt_base = NEXT_E1000_MMIO_VIRT.fetch_add(pages * PAGE_SIZE as u64, Ordering::Relaxed);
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
        .map_err(|_| KernelError::IoError)?;
    }
    Ok((virt_base + offset) as usize)
}

#[inline]
fn reg_read(base: usize, offset: usize) -> u32 {
    // SAFETY: Caller guarantees `base + offset` lies inside mapped BAR0 MMIO.
    unsafe { ptr::read_volatile((base + offset) as *const u32) }
}

#[inline]
fn reg_write(base: usize, offset: usize, val: u32) {
    // SAFETY: Caller guarantees `base + offset` lies inside mapped BAR0 MMIO.
    unsafe { ptr::write_volatile((base + offset) as *mut u32, val) }
}

fn read_eeprom_u16(mmio_va: usize, addr: u8) -> Option<u16> {
    reg_write(mmio_va, REG_EERD, 1 | (u32::from(addr) << 8));
    for _ in 0..100_000 {
        let v = reg_read(mmio_va, REG_EERD);
        if (v & (1 << 4)) != 0 {
            return Some((v >> 16) as u16);
        }
        core::hint::spin_loop();
    }
    None
}

fn read_mac(mmio_va: usize) -> [u8; 6] {
    let ral = reg_read(mmio_va, REG_RAL0);
    let rah = reg_read(mmio_va, REG_RAH0);
    let mac = [
        (ral & 0xFF) as u8,
        ((ral >> 8) & 0xFF) as u8,
        ((ral >> 16) & 0xFF) as u8,
        ((ral >> 24) & 0xFF) as u8,
        (rah & 0xFF) as u8,
        ((rah >> 8) & 0xFF) as u8,
    ];
    if mac.iter().any(|&b| b != 0 && b != 0xFF) {
        return mac;
    }
    if let (Some(w0), Some(w1), Some(w2)) = (
        read_eeprom_u16(mmio_va, 0),
        read_eeprom_u16(mmio_va, 1),
        read_eeprom_u16(mmio_va, 2),
    ) {
        return [
            (w0 & 0xFF) as u8,
            (w0 >> 8) as u8,
            (w1 & 0xFF) as u8,
            (w1 >> 8) as u8,
            (w2 & 0xFF) as u8,
            (w2 >> 8) as u8,
        ];
    }
    [0x52, 0x54, 0x00, 0x12, 0x34, 0x57]
}

/// Discovers and initializes an Intel Gigabit Ethernet controller (`e1000e` / `e1000`).
pub fn init() -> Result<E1000Info, KernelError> {
    let dev = pci::find_device(INTEL_VENDOR_ID, &E1000_DEVICE_IDS).ok_or(KernelError::NotFound)?;
    pci::enable_bus_master(dev.addr);

    let bar0 = pci::read_mmio_bar(dev.addr, 0).ok_or(KernelError::IoError)?;
    if bar0 == 0 {
        return Err(KernelError::IoError);
    }
    let mmio_va = map_mmio(bar0, 0x20000)?;

    // Disable interrupts (polling mode) and reset device.
    reg_write(mmio_va, REG_IMC, 0xFFFF_FFFF);
    let ctrl = reg_read(mmio_va, REG_CTRL);
    reg_write(mmio_va, REG_CTRL, ctrl | CTRL_RST);
    for _ in 0..500_000 {
        if (reg_read(mmio_va, REG_CTRL) & CTRL_RST) == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    reg_write(mmio_va, REG_IMC, 0xFFFF_FFFF);
    let _ = reg_read(mmio_va, REG_STATUS);

    let mac = read_mac(mmio_va);

    // Clear multicast table array.
    for i in 0..128 {
        reg_write(mmio_va, REG_MTA + i * 4, 0);
    }

    // Allocate RX/TX descriptor rings (each fits inside one 4 KiB page: 32 * 16 = 512 B).
    let rx_ring_phys = frame::alloc_zeroed_frame()?;
    let rx_descs = phys_to_virt(rx_ring_phys)
        .map_err(|_| KernelError::BadAddress)?
        .as_u64() as *mut RxDesc;
    let tx_ring_phys = frame::alloc_zeroed_frame()?;
    let tx_descs = phys_to_virt(tx_ring_phys)
        .map_err(|_| KernelError::BadAddress)?
        .as_u64() as *mut TxDesc;

    let mut rx_buf_virt = [ptr::null_mut(); RX_DESC_COUNT];
    for i in (0..RX_DESC_COUNT).step_by(2) {
        let p = frame::alloc_zeroed_frame()?;
        let va = phys_to_virt(p).map_err(|_| KernelError::BadAddress)?.as_u64() as *mut u8;
        rx_buf_virt[i] = va;
        // SAFETY: `va` is a 4 KiB page, so `va + 2048` is valid.
        rx_buf_virt[i + 1] = unsafe { va.add(BUF_STRIDE) };
        // SAFETY: `i` and `i + 1` are within `0..RX_DESC_COUNT`.
        unsafe {
            ptr::write_volatile(
                rx_descs.add(i),
                RxDesc {
                    addr: p.as_u64(),
                    ..RxDesc::default()
                },
            );
            ptr::write_volatile(
                rx_descs.add(i + 1),
                RxDesc {
                    addr: p.as_u64() + BUF_STRIDE as u64,
                    ..RxDesc::default()
                },
            );
        }
    }

    let mut tx_buf_virt = [ptr::null_mut(); TX_DESC_COUNT];
    for i in (0..TX_DESC_COUNT).step_by(2) {
        let p = frame::alloc_zeroed_frame()?;
        let va = phys_to_virt(p).map_err(|_| KernelError::BadAddress)?.as_u64() as *mut u8;
        tx_buf_virt[i] = va;
        // SAFETY: `va` is a 4 KiB page, so `va + 2048` is valid.
        tx_buf_virt[i + 1] = unsafe { va.add(BUF_STRIDE) };
        // SAFETY: `i` and `i + 1` are within `0..TX_DESC_COUNT`.
        unsafe {
            ptr::write_volatile(
                tx_descs.add(i),
                TxDesc {
                    addr: p.as_u64(),
                    status: TX_STATUS_DD,
                    ..TxDesc::default()
                },
            );
            ptr::write_volatile(
                tx_descs.add(i + 1),
                TxDesc {
                    addr: p.as_u64() + BUF_STRIDE as u64,
                    status: TX_STATUS_DD,
                    ..TxDesc::default()
                },
            );
        }
    }

    // Program RX ring
    reg_write(mmio_va, REG_RDBAL, (rx_ring_phys.as_u64() & 0xFFFF_FFFF) as u32);
    reg_write(mmio_va, REG_RDBAH, (rx_ring_phys.as_u64() >> 32) as u32);
    reg_write(mmio_va, REG_RDLEN, (RX_DESC_COUNT * size_of::<RxDesc>()) as u32);
    reg_write(mmio_va, REG_RDH, 0);
    reg_write(mmio_va, REG_RDT, (RX_DESC_COUNT - 1) as u32);

    // Program TX ring
    reg_write(mmio_va, REG_TDBAL, (tx_ring_phys.as_u64() & 0xFFFF_FFFF) as u32);
    reg_write(mmio_va, REG_TDBAH, (tx_ring_phys.as_u64() >> 32) as u32);
    reg_write(mmio_va, REG_TDLEN, (TX_DESC_COUNT * size_of::<TxDesc>()) as u32);
    reg_write(mmio_va, REG_TDH, 0);
    reg_write(mmio_va, REG_TDT, 0);

    // Set link up and enable RX/TX (2 KiB default BSIZE = 00).
    let ctrl = reg_read(mmio_va, REG_CTRL);
    reg_write(mmio_va, REG_CTRL, ctrl | CTRL_SLU);
    reg_write(mmio_va, REG_IMS, 0);
    reg_write(
        mmio_va,
        REG_RCTL,
        RCTL_EN | RCTL_UPE | RCTL_MPE | RCTL_BAM | RCTL_SECRC,
    );
    reg_write(mmio_va, REG_TCTL, TCTL_EN | TCTL_PSP | (15 << 4) | (64 << 12));
    reg_write(mmio_va, REG_TIPG, 0x0060_200A);

    let link_up = (reg_read(mmio_va, REG_STATUS) & (1 << 1)) != 0;

    *E1000E.lock_irqsave() = Some(E1000Device {
        mmio_va,
        mac,
        rx_descs,
        rx_buf_virt,
        rx_cur: 0,
        tx_descs,
        tx_buf_virt,
        tx_cur: 0,
    });

    Ok(E1000Info {
        pci_device: dev.addr.device,
        device_id: dev.device_id,
        mac,
        link_up,
    })
}

pub fn mac_address() -> Option<[u8; 6]> {
    E1000E.lock_irqsave().as_ref().map(|d| d.mac)
}

pub fn send_frame(frame_bytes: &[u8]) -> Result<(), KernelError> {
    if frame_bytes.is_empty() || frame_bytes.len() > MAX_ETH_FRAME {
        return Err(KernelError::InvalidArgument);
    }
    let mut guard = E1000E.lock_irqsave();
    let dev = guard.as_mut().ok_or(KernelError::NotFound)?;
    let idx = dev.tx_cur;

    // Wait briefly if descriptor is still in flight.
    for _ in 0..100_000 {
        // SAFETY: `idx < TX_DESC_COUNT` inside owned DMA ring.
        let status = unsafe { ptr::read_volatile(&(*dev.tx_descs.add(idx)).status) };
        if (status & TX_STATUS_DD) != 0 {
            break;
        }
        core::hint::spin_loop();
    }

    // SAFETY: `dev.tx_buf_virt[idx]` is a valid 2 KiB DMA buffer.
    unsafe {
        ptr::copy_nonoverlapping(
            frame_bytes.as_ptr(),
            dev.tx_buf_virt[idx],
            frame_bytes.len(),
        );
        let d = dev.tx_descs.add(idx);
        ptr::write_volatile(&mut (*d).length, frame_bytes.len() as u16);
        ptr::write_volatile(&mut (*d).cmd, TX_CMD_EOP | TX_CMD_IFCS | TX_CMD_RS);
        ptr::write_volatile(&mut (*d).status, 0);
    }
    fence(Ordering::SeqCst);
    let next = (idx + 1) % TX_DESC_COUNT;
    dev.tx_cur = next;
    reg_write(dev.mmio_va, REG_TDT, next as u32);
    Ok(())
}

pub fn poll_frame(out: &mut [u8]) -> Result<Option<usize>, KernelError> {
    let mut guard = E1000E.lock_irqsave();
    let dev = guard.as_mut().ok_or(KernelError::NotFound)?;
    let idx = dev.rx_cur;

    // SAFETY: `idx < RX_DESC_COUNT` inside owned DMA ring.
    let desc = unsafe { ptr::read_volatile(dev.rx_descs.add(idx)) };
    if (desc.status & RX_STATUS_DD) == 0 {
        return Ok(None);
    }

    let len = if (desc.status & RX_STATUS_EOP) != 0 {
        usize::from(desc.length).min(out.len()).min(BUF_STRIDE)
    } else {
        0
    };
    if len > 0 {
        // SAFETY: `dev.rx_buf_virt[idx]` holds `len` bytes received by the NIC.
        unsafe {
            ptr::copy_nonoverlapping(dev.rx_buf_virt[idx], out.as_mut_ptr(), len);
        }
    }

    // Return descriptor to hardware.
    // SAFETY: `idx < RX_DESC_COUNT` inside owned DMA ring.
    unsafe {
        let d = dev.rx_descs.add(idx);
        ptr::write_volatile(&mut (*d).status, 0);
    }
    fence(Ordering::SeqCst);
    reg_write(dev.mmio_va, REG_RDT, idx as u32);
    dev.rx_cur = (idx + 1) % RX_DESC_COUNT;

    if len > 0 {
        Ok(Some(len))
    } else {
        Ok(None)
    }
}
