#[unsafe(no_mangle)]
pub extern "C" fn roket_lkpi_log_bytes(ptr: *const u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    let Some(h) = crate::host() else {
        return;
    };
    // SAFETY: Caller guarantees `ptr[..len]` is valid readable memory.
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len.min(512)) };
    if let Ok(s) = core::str::from_utf8(bytes) {
        h.log_str(s);
    }
}
