use core::arch::asm;
use core::cell::UnsafeCell;
use core::hint::spin_loop;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, Ordering};

#[inline]
fn save_flags_and_cli() -> bool {
    let rflags: u64;
    // SAFETY: Reading RFLAGS and executing `cli` in CPL0 masks interrupts
    // without modifying memory state.
    unsafe {
        asm!(
            "pushfq",
            "pop {}",
            "cli",
            out(reg) rflags,
            options(nomem, preserves_flags),
        );
    }
    (rflags & (1 << 9)) != 0
}

#[inline]
fn restore_if(was_enabled: bool) {
    if was_enabled {
        // SAFETY: Re-enabling interrupts in CPL0 restores the caller's IF state.
        unsafe {
            asm!("sti", options(nomem, nostack, preserves_flags));
        }
    }
}

/// Minimal no_std spinlock for early boot synchronization.
pub struct SpinLock<T> {
    locked: AtomicBool,
    data: UnsafeCell<T>,
}

// SAFETY: `SpinLock<T>` provides mutual exclusion via atomic acquire/release
// operations, so sharing `&SpinLock<T>` across cores is safe whenever `T: Send`.
unsafe impl<T: Send> Sync for SpinLock<T> {}
// SAFETY: Moving a `SpinLock<T>` across cores is safe whenever `T: Send`.
unsafe impl<T: Send> Send for SpinLock<T> {}

impl<T> SpinLock<T> {
    pub const fn new(value: T) -> Self {
        Self {
            locked: AtomicBool::new(false),
            data: UnsafeCell::new(value),
        }
    }

    pub fn lock(&self) -> SpinLockGuard<'_, T> {
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            while self.locked.load(Ordering::Relaxed) {
                spin_loop();
            }
        }
        SpinLockGuard {
            lock: self,
            irq_was_enabled: None,
        }
    }

    /// Acquires the spinlock with local hardware interrupts disabled, restoring
    /// the previous `RFLAGS.IF` state when the guard is dropped.
    pub fn lock_irqsave(&self) -> SpinLockGuard<'_, T> {
        let was_enabled = save_flags_and_cli();
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            while self.locked.load(Ordering::Relaxed) {
                spin_loop();
            }
        }
        SpinLockGuard {
            lock: self,
            irq_was_enabled: Some(was_enabled),
        }
    }

    /// Forcefully unlocks the spinlock.
    ///
    /// # Safety
    /// Must only be called in fatal panic paths where all other execution has
    /// ceased or been aborted and exclusive access to the inner data is needed
    /// for emergency diagnostics.
    pub unsafe fn force_unlock(&self) {
        self.locked.store(false, Ordering::Release);
    }
}

pub struct SpinLockGuard<'a, T> {
    lock: &'a SpinLock<T>,
    irq_was_enabled: Option<bool>,
}

impl<T> Deref for SpinLockGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        // SAFETY: The guard holds the spinlock exclusively.
        unsafe { &*self.lock.data.get() }
    }
}

impl<T> DerefMut for SpinLockGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        // SAFETY: The guard holds exclusive mutable access via the spinlock.
        unsafe { &mut *self.lock.data.get() }
    }
}

impl<T> Drop for SpinLockGuard<'_, T> {
    fn drop(&mut self) {
        self.lock.locked.store(false, Ordering::Release);
        if let Some(was_enabled) = self.irq_was_enabled {
            restore_if(was_enabled);
        }
    }
}
