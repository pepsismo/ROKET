#[unsafe(no_mangle)]
pub extern "C" fn roket_lkpi_jiffies() -> u64 {
    // HZ = 100 (10 ms per jiffy).
    crate::host().map(|h| h.monotonic_ms() / 10).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn udelay(usecs: u64) {
    if let Some(h) = crate::host() {
        h.busy_wait_us(usecs);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn mdelay(msecs: u64) {
    udelay(msecs.saturating_mul(1000));
}

#[unsafe(no_mangle)]
pub extern "C" fn msleep(msecs: u32) {
    mdelay(u64::from(msecs));
}
