use alloc::boxed::Box;
use core::ptr;

#[repr(C)]
pub struct LinuxFirmware {
    pub size: usize,
    pub data: *const u8,
}

#[unsafe(no_mangle)]
pub extern "C" fn request_firmware(
    fw_out: *mut *const LinuxFirmware,
    name: *const u8,
    _dev: *mut core::ffi::c_void,
) -> i32 {
    if fw_out.is_null() || name.is_null() {
        return -22; // -EINVAL
    }
    // SAFETY: Caller passes a valid `fw_out` pointer.
    unsafe {
        ptr::write(fw_out, ptr::null());
    }
    let Some(h) = crate::host() else {
        return -19; // -ENODEV
    };
    let mut len = 0usize;
    while len < 256 {
        // SAFETY: Bounded scan for NUL terminator on caller C string.
        let b = unsafe { ptr::read(name.add(len)) };
        if b == 0 {
            break;
        }
        len += 1;
    }
    // SAFETY: `name[..len]` is valid initialized memory.
    let slice = unsafe { core::slice::from_raw_parts(name, len) };
    let Ok(name_str) = core::str::from_utf8(slice) else {
        return -22;
    };
    let Some(bytes) = h.load_firmware(name_str) else {
        return -2; // -ENOENT
    };
    let size = bytes.len();
    let leaked = Box::leak(bytes.into_boxed_slice());
    let fw = Box::into_raw(Box::new(LinuxFirmware {
        size,
        data: leaked.as_ptr(),
    }));
    // SAFETY: Caller passed a valid `fw_out` pointer.
    unsafe {
        ptr::write(fw_out, fw);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn release_firmware(fw: *const LinuxFirmware) {
    if fw.is_null() {
        return;
    }
    // SAFETY: `fw` was allocated by `request_firmware` via `Box::into_raw`.
    unsafe {
        let boxed = Box::from_raw(fw as *mut LinuxFirmware);
        if !boxed.data.is_null() && boxed.size > 0 {
            let slice_ptr = ptr::slice_from_raw_parts_mut(boxed.data as *mut u8, boxed.size);
            drop(Box::from_raw(slice_ptr));
        }
    }
}
