use core::sync::atomic::{AtomicU32, Ordering};

#[repr(C)]
pub struct WorkStruct {
    pub func: Option<extern "C" fn(*mut WorkStruct)>,
    pub pending: AtomicU32,
}

#[unsafe(no_mangle)]
pub extern "C" fn roket_lkpi_schedule_work(work: *mut WorkStruct) -> bool {
    if work.is_null() {
        return false;
    }
    // SAFETY: Caller passes a valid `WorkStruct`.
    let (func, was_pending) = unsafe {
        let was = (*work).pending.swap(1, Ordering::AcqRel);
        ((*work).func, was)
    };
    if was_pending != 0 {
        return false;
    }
    if let Some(f) = func {
        f(work);
    }
    // SAFETY: Work finished running synchronously.
    unsafe {
        (*work).pending.store(0, Ordering::Release);
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn roket_lkpi_flush_work(work: *mut WorkStruct) -> bool {
    if work.is_null() {
        return false;
    }
    // Works execute synchronously in `schedule_work`, so flushing always completes immediately.
    true
}
