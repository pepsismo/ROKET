use alloc::vec::Vec;

use crate::drivers::{ahci, virtio_blk};
use crate::error::KernelError;
use crate::sync::spinlock::SpinLock;

pub const SECTOR_SIZE: usize = 512;

#[derive(Clone, Copy)]
enum BlockBackend {
    VirtioBlk(usize),
    Ahci(usize),
}

static BLOCK_DEVICES: SpinLock<Vec<BlockBackend>> = SpinLock::new(Vec::new());

pub fn register_virtio(count: usize) {
    let mut devs = BLOCK_DEVICES.lock_irqsave();
    for i in 0..count {
        devs.push(BlockBackend::VirtioBlk(i));
    }
}

pub fn register_ahci(count: usize) {
    let mut devs = BLOCK_DEVICES.lock_irqsave();
    for i in 0..count {
        devs.push(BlockBackend::Ahci(i));
    }
}

pub fn device_count() -> usize {
    BLOCK_DEVICES.lock_irqsave().len()
}

pub fn read_sectors_dev(
    dev_idx: usize,
    start_sector: u64,
    buf: &mut [u8],
) -> Result<(), KernelError> {
    let backend = *BLOCK_DEVICES
        .lock_irqsave()
        .get(dev_idx)
        .ok_or(KernelError::NotFound)?;
    match backend {
        BlockBackend::VirtioBlk(i) => virtio_blk::read_sectors_dev(i, start_sector, buf),
        BlockBackend::Ahci(i) => ahci::read_sectors_dev(i, start_sector, buf),
    }
}

pub fn write_sectors_dev(
    dev_idx: usize,
    start_sector: u64,
    buf: &[u8],
) -> Result<(), KernelError> {
    let backend = *BLOCK_DEVICES
        .lock_irqsave()
        .get(dev_idx)
        .ok_or(KernelError::NotFound)?;
    match backend {
        BlockBackend::VirtioBlk(i) => virtio_blk::write_sectors_dev(i, start_sector, buf),
        BlockBackend::Ahci(i) => ahci::write_sectors_dev(i, start_sector, buf),
    }
}

pub fn read_sectors(start_sector: u64, buf: &mut [u8]) -> Result<(), KernelError> {
    read_sectors_dev(0, start_sector, buf)
}

pub fn write_sectors(start_sector: u64, buf: &[u8]) -> Result<(), KernelError> {
    write_sectors_dev(0, start_sector, buf)
}
