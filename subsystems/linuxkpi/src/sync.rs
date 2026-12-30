use core::sync::atomic::{AtomicU32, Ordering};

#[repr(C)]
pub struct SpinlockT {
    pub locked: AtomicU32,
}

#[repr(C)]
pub struct MutexT {
    pub locked: AtomicU32,
}

#[unsafe(no_mangle)]
pub extern "C" fn roket_lkpi_spin_init(lock: *mut SpinlockT) {
    if lock.is_null() {
        return;
    }
    // SAFETY: Caller passes a valid `SpinlockT`.
    unsafe {
        (*lock).locked.store(0, Ordering::Release);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn roket_lkpi_spin_lock_irqsave(lock: *mut SpinlockT) -> u64 {
    let flags = crate::host().map(|h| h.irq_save_disable()).unwrap_or(0);
    if !lock.is_null() {
        // SAFETY: Caller passes a valid `SpinlockT`.
        let l = unsafe { &(*lock).locked };
        while l
            .compare_exchange_weak(0, 1, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
    }
    flags
}

#[unsafe(no_mangle)]
pub extern "C" fn roket_lkpi_spin_unlock_irqrestore(lock: *mut SpinlockT, flags: u64) {
    if !lock.is_null() {
        // SAFETY: Caller holds `lock`.
        unsafe {
            (*lock).locked.store(0, Ordering::Release);
        }
    }
    if let Some(h) = crate::host() {
        h.irq_restore(flags);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn roket_lkpi_mutex_init(m: *mut MutexT) {
    if m.is_null() {
        return;
    }
    // SAFETY: Caller passes a valid `MutexT`.
    unsafe {
        (*m).locked.store(0, Ordering::Release);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn roket_lkpi_mutex_lock(m: *mut MutexT) {
    if m.is_null() {
        return;
    }
    // SAFETY: Caller passes a valid `MutexT`.
    let l = unsafe { &(*m).locked };
    while l
        .compare_exchange_weak(0, 1, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn roket_lkpi_mutex_unlock(m: *mut MutexT) {
    if m.is_null() {
        return;
    }
    // SAFETY: Caller holds `m`.
    unsafe {
        (*m).locked.store(0, Ordering::Release);
    }
}
