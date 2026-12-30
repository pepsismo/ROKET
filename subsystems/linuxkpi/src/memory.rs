use core::ffi::c_void;
use core::ptr;

const HDR_SIZE: usize = 16;
const PAGE_SIZE: usize = 4096;

#[unsafe(no_mangle)]
pub extern "C" fn kmalloc(size: usize, _flags: u32) -> *mut c_void {
    let Some(h) = crate::host() else {
        return ptr::null_mut();
    };
    if size == 0 {
        return ptr::null_mut();
    }
    let Some(total) = size.checked_add(HDR_SIZE) else {
        return ptr::null_mut();
    };
    let raw = h.alloc_bytes(total, HDR_SIZE);
    if raw.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: `raw` is 16-byte aligned and holds at least `HDR_SIZE` bytes.
    unsafe {
        ptr::write(raw as *mut usize, total);
        raw.add(HDR_SIZE) as *mut c_void
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn kzalloc(size: usize, flags: u32) -> *mut c_void {
    let p = kmalloc(size, flags);
    if !p.is_null() && size > 0 {
        // SAFETY: `p` points to `size` freshly allocated writable bytes.
        unsafe {
            ptr::write_bytes(p as *mut u8, 0, size);
        }
    }
    p
}

#[unsafe(no_mangle)]
pub extern "C" fn kcalloc(n: usize, size: usize, flags: u32) -> *mut c_void {
    let Some(total) = n.checked_mul(size) else {
        return ptr::null_mut();
    };
    kzalloc(total, flags)
}

#[unsafe(no_mangle)]
pub extern "C" fn kfree(p: *const c_void) {
    if p.is_null() {
        return;
    }
    let Some(h) = crate::host() else {
        return;
    };
    // SAFETY: `p` was returned by `kmalloc` which stored `total` `HDR_SIZE` bytes before `p`.
    unsafe {
        let raw = (p as *mut u8).sub(HDR_SIZE);
        let total = ptr::read(raw as *const usize);
        if total >= HDR_SIZE {
            h.dealloc_bytes(raw, total, HDR_SIZE);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ioremap(phys_addr: u64, size: usize) -> *mut c_void {
    let Some(h) = crate::host() else {
        return ptr::null_mut();
    };
    match h.map_mmio(phys_addr, size) {
        Some(va) => va as *mut c_void,
        None => ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn iounmap(addr: *mut c_void) {
    if addr.is_null() {
        return;
    }
    if let Some(h) = crate::host() {
        h.unmap_mmio(addr as usize, 0);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dma_alloc_coherent(
    _dev: *mut c_void,
    size: usize,
    dma_handle: *mut u64,
    _gfp: u32,
) -> *mut c_void {
    if size == 0 || dma_handle.is_null() {
        return ptr::null_mut();
    }
    let Some(h) = crate::host() else {
        return ptr::null_mut();
    };
    let pages = size.div_ceil(PAGE_SIZE);
    let Some((virt, phys)) = h.alloc_dma_pages(pages) else {
        return ptr::null_mut();
    };
    // SAFETY: Caller passed a valid non-null `dma_handle` out-pointer.
    unsafe {
        ptr::write(dma_handle, phys);
    }
    virt as *mut c_void
}

#[unsafe(no_mangle)]
pub extern "C" fn dma_free_coherent(
    _dev: *mut c_void,
    size: usize,
    _cpu_addr: *mut c_void,
    dma_handle: u64,
) {
    if size == 0 || dma_handle == 0 {
        return;
    }
    if let Some(h) = crate::host() {
        h.free_dma_pages(dma_handle, size.div_ceil(PAGE_SIZE));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dma_set_mask_and_coherent(_dev: *mut c_void, _mask: u64) -> i32 {
    0
}
