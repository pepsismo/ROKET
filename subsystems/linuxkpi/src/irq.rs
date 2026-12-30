use core::ffi::c_void;

#[unsafe(no_mangle)]
pub extern "C" fn request_irq(
    irq: u32,
    handler: Option<extern "C" fn(i32, *mut c_void) -> i32>,
    _flags: u64,
    _name: *const u8,
    dev_id: *mut c_void,
) -> i32 {
    let Some(h) = crate::host() else {
        return -19; // -ENODEV
    };
    let Some(handler_fn) = handler else {
        return -22; // -EINVAL
    };
    h.register_irq(irq, handler_fn, dev_id)
}

#[unsafe(no_mangle)]
pub extern "C" fn free_irq(irq: u32, dev_id: *mut c_void) {
    if let Some(h) = crate::host() {
        h.unregister_irq(irq, dev_id);
    }
}
