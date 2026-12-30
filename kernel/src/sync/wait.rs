use alloc::string::String;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::arch::x86_64::idt;
use crate::error::KernelError;
use crate::mm::{self, VirtAddr, paging, uaccess};
use crate::object::{EventObject, SectionObject};
use crate::sync::spinlock::SpinLock;
use crate::task;

struct AddrWaiter {
    phys_key: u64,
    bitset: u32,
    woken: Arc<AtomicBool>,
}

const MAX_NAMED_EVENTS: usize = 64;
const MAX_NAMED_SECTIONS: usize = 64;

static ADDR_WAITERS: SpinLock<Vec<AddrWaiter>> = SpinLock::new(Vec::new());
static NAMED_EVENTS: SpinLock<Vec<(String, Weak<EventObject>)>> = SpinLock::new(Vec::new());
static NAMED_SECTIONS: SpinLock<Vec<(String, Weak<SectionObject>)>> = SpinLock::new(Vec::new());

fn resolve_user_phys_key(user_addr: u64, width_bytes: usize) -> Result<u64, KernelError> {
    if (width_bytes != 4 && width_bytes != 8)
        || user_addr == 0
        || (user_addr & (width_bytes as u64 - 1)) != 0
    {
        return Err(KernelError::InvalidArgument);
    }
    let Some(end_addr) = user_addr.checked_add(width_bytes as u64 - 1) else {
        return Err(KernelError::BadAddress);
    };
    if end_addr > mm::USER_MAX_ADDR {
        return Err(KernelError::BadAddress);
    }
    let pml4 = task::current_process()
        .map(|p| p.pml4())
        .unwrap_or_else(paging::active_pml4);
    let page_base = user_addr & !mm::PAGE_MASK;
    let page_off = user_addr & mm::PAGE_MASK;
    let _ = paging::resolve_cow_fault_in(pml4, VirtAddr(page_base));
    let frame_phys =
        paging::translate_in(pml4, VirtAddr(page_base)).ok_or(KernelError::BadAddress)?;
    Ok(frame_phys.as_u64() | page_off)
}

/// Atomically compares `*user_addr` (`4` or `8` bytes little-endian) with `expected`
/// and blocks until woken by `wake_user_addr` or `timeout_ns` elapses.
///
/// Returns:
/// - `Ok(true)` if the thread blocked and was woken,
/// - `Ok(false)` if `*user_addr != expected` at entry (no wait performed),
/// - `Err(KernelError::TimedOut)` if `timeout_ns` elapsed before a wakeup.
pub fn wait_on_user_addr(
    user_addr: u64,
    width_bytes: usize,
    expected: u64,
    timeout_ns: Option<u64>,
) -> Result<bool, KernelError> {
    wait_on_user_addr_bitset(user_addr, width_bytes, expected, timeout_ns, u32::MAX)
}

/// Same as `wait_on_user_addr`, filtering wakeups by `bitset` (`FUTEX_WAIT_BITSET`).
pub fn wait_on_user_addr_bitset(
    user_addr: u64,
    width_bytes: usize,
    expected: u64,
    timeout_ns: Option<u64>,
    bitset: u32,
) -> Result<bool, KernelError> {
    if bitset == 0 {
        return Err(KernelError::InvalidArgument);
    }
    let phys_key = resolve_user_phys_key(user_addr, width_bytes)?;

    let woken = {
        let mut queue = ADDR_WAITERS.lock_irqsave();
        let actual = if width_bytes == 4 {
            let mut raw = [0u8; 4];
            uaccess::copy_from_user(&mut raw, user_addr)?;
            u64::from(u32::from_le_bytes(raw))
        } else {
            let mut raw = [0u8; 8];
            uaccess::copy_from_user(&mut raw, user_addr)?;
            u64::from_le_bytes(raw)
        };
        if actual != expected {
            return Ok(false);
        }
        if timeout_ns == Some(0) {
            return Err(KernelError::TimedOut);
        }
        let flag = Arc::new(AtomicBool::new(false));
        queue.push(AddrWaiter {
            phys_key,
            bitset,
            woken: Arc::clone(&flag),
        });
        flag
    };

    let start_ticks = idt::timer_ticks();
    let deadline_ticks =
        timeout_ns.map(|ns| start_ticks.saturating_add(ns.div_ceil(10_000_000).max(1)));
    let mut spins = 0u32;

    loop {
        if woken.load(Ordering::Acquire) {
            return Ok(true);
        }
        if let Some(dl) = deadline_ticks
            && idt::timer_ticks() >= dl
        {
            let mut queue = ADDR_WAITERS.lock_irqsave();
            queue.retain(|w| !Arc::ptr_eq(&w.woken, &woken));
            return if woken.load(Ordering::Acquire) {
                Ok(true)
            } else {
                Err(KernelError::TimedOut)
            };
        }
        task::park_or_yield_step(&mut spins);
    }
}

/// Wakes up to `max_wake` threads currently blocked on `user_addr`, returning the
/// number of woken waiters.
pub fn wake_user_addr(
    user_addr: u64,
    width_bytes: usize,
    max_wake: usize,
) -> Result<usize, KernelError> {
    wake_user_addr_bitset(user_addr, width_bytes, max_wake, u32::MAX)
}

/// Same as `wake_user_addr`, matching only waiters whose `bitset & mask != 0`.
pub fn wake_user_addr_bitset(
    user_addr: u64,
    width_bytes: usize,
    max_wake: usize,
    bitset: u32,
) -> Result<usize, KernelError> {
    if bitset == 0 {
        return Err(KernelError::InvalidArgument);
    }
    let phys_key = resolve_user_phys_key(user_addr, width_bytes)?;
    if max_wake == 0 {
        return Ok(0);
    }

    let mut queue = ADDR_WAITERS.lock_irqsave();
    let mut woken_count = 0usize;
    let mut idx = 0usize;
    while idx < queue.len() && woken_count < max_wake {
        if queue[idx].phys_key == phys_key && (queue[idx].bitset & bitset) != 0 {
            let entry = queue.remove(idx);
            entry.woken.store(true, Ordering::Release);
            woken_count += 1;
        } else {
            idx += 1;
        }
    }
    Ok(woken_count)
}

/// Atomically verifies `*uaddr == cmp_val` (if `Some`), wakes up to `max_wake`
/// waiters on `uaddr`, and requeues up to `max_requeue` remaining waiters onto `uaddr2`.
pub fn requeue_user_addr(
    uaddr: u64,
    uaddr2: u64,
    width_bytes: usize,
    max_wake: usize,
    max_requeue: usize,
    cmp_val: Option<u32>,
) -> Result<usize, KernelError> {
    let key1 = resolve_user_phys_key(uaddr, width_bytes)?;
    let key2 = resolve_user_phys_key(uaddr2, width_bytes)?;

    let mut queue = ADDR_WAITERS.lock_irqsave();
    if let Some(expected) = cmp_val {
        let mut raw = [0u8; 4];
        uaccess::copy_from_user(&mut raw, uaddr)?;
        if u32::from_le_bytes(raw) != expected {
            return Err(KernelError::WouldBlock);
        }
    }

    let mut woken_count = 0usize;
    let mut requeued_count = 0usize;
    let mut idx = 0usize;
    while idx < queue.len() && (woken_count < max_wake || requeued_count < max_requeue) {
        if queue[idx].phys_key == key1 {
            if woken_count < max_wake {
                let entry = queue.remove(idx);
                entry.woken.store(true, Ordering::Release);
                woken_count += 1;
                continue;
            }
            if requeued_count < max_requeue {
                queue[idx].phys_key = key2;
                requeued_count += 1;
            }
        }
        idx += 1;
    }
    Ok(woken_count)
}

/// Opens an existing live named `EventObject` or creates a new one, returning
/// `(event_arc, already_existed)`. Entries are held via `Weak` references so the
/// named event is automatically destroyed once its last open handle is closed.
pub fn open_or_create_named_event(
    name: &str,
    manual_reset: bool,
    initial: bool,
) -> Result<(Arc<EventObject>, bool), KernelError> {
    if name.is_empty() || name.len() > 128 {
        return Err(KernelError::InvalidArgument);
    }
    let mut table = NAMED_EVENTS.lock_irqsave();
    table.retain(|(_, weak)| weak.strong_count() > 0);
    if let Some((_, weak)) = table.iter().find(|(n, _)| n == name)
        && let Some(ev) = weak.upgrade()
    {
        return Ok((ev, true));
    }
    if table.len() >= MAX_NAMED_EVENTS {
        return Err(KernelError::OutOfMemory);
    }
    let ev = Arc::new(EventObject::with_mode(manual_reset, initial));
    table.push((String::from(name), Arc::downgrade(&ev)));
    Ok((ev, false))
}

/// Opens an existing live named `SectionObject` or constructs and registers a new
/// one via `create_fn`, returning `(section_arc, already_existed)`. Held via `Weak`
/// so the named section disappears once all handles and mapped views are released.
pub fn open_or_create_named_section<F>(
    name: &str,
    create_fn: F,
) -> Result<(Arc<SectionObject>, bool), KernelError>
where
    F: FnOnce() -> Result<SectionObject, KernelError>,
{
    if name.is_empty() || name.len() > 128 {
        return Err(KernelError::InvalidArgument);
    }
    let mut table = NAMED_SECTIONS.lock_irqsave();
    table.retain(|(_, weak)| weak.strong_count() > 0);
    if let Some((_, weak)) = table.iter().find(|(n, _)| n == name)
        && let Some(sec) = weak.upgrade()
    {
        return Ok((sec, true));
    }
    if table.len() >= MAX_NAMED_SECTIONS {
        return Err(KernelError::OutOfMemory);
    }
    let sec = Arc::new(create_fn()?);
    table.push((String::from(name), Arc::downgrade(&sec)));
    Ok((sec, false))
}
