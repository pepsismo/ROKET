use crate::drivers::{e1000e, virtio_net};
use crate::error::KernelError;

pub const MAX_ETH_FRAME: usize = 1514;

pub fn mac_address() -> Option<[u8; 6]> {
    virtio_net::mac_address().or_else(e1000e::mac_address)
}

pub fn send_frame(frame: &[u8]) -> Result<(), KernelError> {
    if virtio_net::mac_address().is_some() {
        virtio_net::send_frame(frame)
    } else if e1000e::mac_address().is_some() {
        e1000e::send_frame(frame)
    } else {
        Err(KernelError::NotFound)
    }
}

pub fn poll_frame(out: &mut [u8]) -> Result<Option<usize>, KernelError> {
    if virtio_net::mac_address().is_some() {
        virtio_net::poll_frame(out)
    } else if e1000e::mac_address().is_some() {
        e1000e::poll_frame(out)
    } else {
        Err(KernelError::NotFound)
    }
}
