use alloc::sync::Arc;

use crate::arch::x86_64::idt;
use crate::error::KernelError;
use crate::object::{KernelObject, ObjectKind};
use crate::sync::spinlock::SpinLock;
use crate::task;

const NS_PER_TICK: u64 = 10_000_000; // 100 Hz LAPIC timer = 10 ms/tick

#[inline]
fn now_ns() -> u64 {
    idt::timer_ticks().saturating_mul(NS_PER_TICK)
}

struct TimerState {
    deadline_ns: u64,
    interval_ns: u64,
    pending_expirations: u64,
}

impl TimerState {
    fn refresh(&mut self, now: u64) {
        if self.deadline_ns == 0 || now < self.deadline_ns {
            return;
        }
        if self.interval_ns == 0 {
            self.pending_expirations = self.pending_expirations.saturating_add(1);
            self.deadline_ns = 0;
        } else {
            let elapsed = now.saturating_sub(self.deadline_ns);
            let fires = elapsed / self.interval_ns + 1;
            self.pending_expirations = self.pending_expirations.saturating_add(fires);
            self.deadline_ns = self
                .deadline_ns
                .saturating_add(fires.saturating_mul(self.interval_ns));
        }
    }

    fn remaining_ns(&mut self, now: u64) -> u64 {
        self.refresh(now);
        if self.deadline_ns == 0 {
            0
        } else {
            self.deadline_ns.saturating_sub(now)
        }
    }
}

/// Neutral monotonic/wall-clock timer descriptor object (`timerfd`).
pub struct TimerObject {
    state: SpinLock<TimerState>,
}

impl TimerObject {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            state: SpinLock::new(TimerState {
                deadline_ns: 0,
                interval_ns: 0,
                pending_expirations: 0,
            }),
        })
    }
}

impl KernelObject for TimerObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Timer
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        self.read_with_mode(buf, false)
    }

    fn read_with_mode(&self, buf: &mut [u8], nonblock: bool) -> Result<usize, KernelError> {
        if buf.len() < 8 {
            return Err(KernelError::InvalidArgument);
        }
        let mut spins = 0u32;
        loop {
            {
                let mut st = self.state.lock_irqsave();
                st.refresh(now_ns());
                if st.pending_expirations > 0 {
                    let count = st.pending_expirations;
                    st.pending_expirations = 0;
                    buf[..8].copy_from_slice(&count.to_le_bytes());
                    return Ok(8);
                }
            }
            if nonblock {
                return Err(KernelError::WouldBlock);
            }
            task::park_or_yield_step(&mut spins);
        }
    }

    fn poll_status(&self) -> (bool, bool) {
        let mut st = self.state.lock_irqsave();
        st.refresh(now_ns());
        (st.pending_expirations > 0, false)
    }

    fn is_signaled(&self) -> bool {
        let mut st = self.state.lock_irqsave();
        st.refresh(now_ns());
        st.pending_expirations > 0
    }

    fn timer_set(
        &self,
        abstime: bool,
        value_ns: u64,
        interval_ns: u64,
    ) -> Result<(u64, u64), KernelError> {
        let now = now_ns();
        let mut st = self.state.lock_irqsave();
        let old = (st.remaining_ns(now), st.interval_ns);
        st.pending_expirations = 0;
        if value_ns == 0 {
            st.deadline_ns = 0;
            st.interval_ns = 0;
        } else if abstime {
            st.deadline_ns = value_ns;
            st.interval_ns = interval_ns;
            st.refresh(now);
        } else {
            st.deadline_ns = now.saturating_add(value_ns);
            st.interval_ns = interval_ns;
        }
        Ok(old)
    }

    fn timer_get(&self) -> Result<(u64, u64), KernelError> {
        let now = now_ns();
        let mut st = self.state.lock_irqsave();
        Ok((st.remaining_ns(now), st.interval_ns))
    }
}
