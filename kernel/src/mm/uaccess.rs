use core::ptr;

use crate::error::KernelError;
use crate::mm::{PAGE_MASK, PAGE_SIZE, USER_MAX_ADDR, VirtAddr, paging};

/// Validates that `[user_addr, user_addr + len)` is non-null, does not overflow,
/// stays strictly within canonical user space, and every spanned 4 KiB page is
/// mapped with `USER` (and `WRITABLE` when `require_writable` is true).
pub fn validate_user_range(
    user_addr: u64,
    len: usize,
    require_writable: bool,
) -> Result<(), KernelError> {
    if len == 0 {
        return Ok(());
    }
    if user_addr == 0 {
        return Err(KernelError::BadAddress);
    }
    let end = user_addr
        .checked_add(len as u64)
        .ok_or(KernelError::BadAddress)?;
    if end > USER_MAX_ADDR {
        return Err(KernelError::BadAddress);
    }

    let mut page = user_addr & !PAGE_MASK;
    while page < end {
        if !paging::is_user_accessible(VirtAddr(page), require_writable) {
            let cow_resolved =
                require_writable && paging::resolve_cow_fault(VirtAddr(page)).is_ok();
            if !cow_resolved
                && crate::mm::try_fault_in_user_page(VirtAddr(page), require_writable).is_err()
            {
                return Err(KernelError::BadAddress);
            }
        }
        page = match page.checked_add(PAGE_SIZE as u64) {
            Some(next) => next,
            None => return Err(KernelError::BadAddress),
        };
    }

    Ok(())
}

/// Safely copies `dst.len()` bytes from user-space address `user_src` into `dst`.
pub fn copy_from_user(dst: &mut [u8], user_src: u64) -> Result<(), KernelError> {
    validate_user_range(user_src, dst.len(), false)?;
    if dst.is_empty() {
        return Ok(());
    }

    let src_ptr = user_src as *const u8;
    // SAFETY: `validate_user_range` verified that `[user_src, user_src + dst.len())`
    // is within canonical user space and every page is mapped `PRESENT | USER`.
    // Byte-by-byte volatile reads avoid alignment requirements and aliasing UB.
    unsafe {
        for (i, slot) in dst.iter_mut().enumerate() {
            *slot = ptr::read_volatile(src_ptr.add(i));
        }
    }
    Ok(())
}

/// Safely copies `src` into user-space address `user_dst`.
pub fn copy_to_user(user_dst: u64, src: &[u8]) -> Result<(), KernelError> {
    validate_user_range(user_dst, src.len(), true)?;
    if src.is_empty() {
        return Ok(());
    }

    let dst_ptr = user_dst as *mut u8;
    // SAFETY: `validate_user_range` verified that `[user_dst, user_dst + src.len())`
    // is within canonical user space and every page is mapped `PRESENT | USER | WRITABLE`.
    unsafe {
        for (i, &byte) in src.iter().enumerate() {
            ptr::write_volatile(dst_ptr.add(i), byte);
        }
    }
    Ok(())
}
