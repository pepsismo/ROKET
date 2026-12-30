//! ABI-neutral pseudo-terminal (PTY) pairs backing `/dev/ptmx` and `/dev/pts/<n>`.

use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::drivers::keyboard::ConsoleMode;
use crate::error::KernelError;
use crate::object::{KernelObject, ObjectKind, ObjectMeta};
use crate::sync::spinlock::SpinLock;
use crate::task;

const MAX_PTYS: usize = 16;
const PTY_BUF_CAP: usize = 4096;

struct RingBuf {
    data: [u8; PTY_BUF_CAP],
    head: usize,
    len: usize,
}

impl RingBuf {
    const fn new() -> Self {
        Self {
            data: [0; PTY_BUF_CAP],
            head: 0,
            len: 0,
        }
    }

    #[inline]
    fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    fn is_full(&self) -> bool {
        self.len >= PTY_BUF_CAP
    }

    fn push(&mut self, b: u8) -> bool {
        if self.len >= PTY_BUF_CAP {
            return false;
        }
        let idx = (self.head + self.len) % PTY_BUF_CAP;
        self.data[idx] = b;
        self.len += 1;
        true
    }

    fn pop(&mut self) -> Option<u8> {
        if self.len == 0 {
            return None;
        }
        let b = self.data[self.head];
        self.head = (self.head + 1) % PTY_BUF_CAP;
        self.len -= 1;
        Some(b)
    }

    fn push_slice(&mut self, src: &[u8]) -> usize {
        let mut n = 0usize;
        for &b in src {
            if !self.push(b) {
                break;
            }
            n += 1;
        }
        n
    }

    fn pop_slice(&mut self, dst: &mut [u8]) -> usize {
        let mut n = 0usize;
        for slot in dst.iter_mut() {
            let Some(b) = self.pop() else {
                break;
            };
            *slot = b;
            n += 1;
        }
        n
    }
}

struct PtyInner {
    m2s: RingBuf,
    s2m: RingBuf,
    line_buf: Vec<u8>,
    mode: ConsoleMode,
    cols: u16,
    rows: u16,
    locked: bool,
    master_open: usize,
    slave_open: usize,
}

impl PtyInner {
    fn new() -> Self {
        Self {
            m2s: RingBuf::new(),
            s2m: RingBuf::new(),
            line_buf: Vec::new(),
            mode: ConsoleMode::default(),
            cols: 80,
            rows: 25,
            locked: true,
            master_open: 1,
            slave_open: 0,
        }
    }
}

struct PtyTable {
    slots: [Option<Arc<SpinLock<PtyInner>>>; MAX_PTYS],
}

impl PtyTable {
    const fn empty() -> Self {
        const NONE: Option<Arc<SpinLock<PtyInner>>> = None;
        Self {
            slots: [NONE; MAX_PTYS],
        }
    }
}

static PTY_TABLE: SpinLock<PtyTable> = SpinLock::new(PtyTable::empty());

fn maybe_release_slot(id: u32, pair: &Arc<SpinLock<PtyInner>>) {
    let should_free = {
        let inner = pair.lock_irqsave();
        inner.master_open == 0 && inner.slave_open == 0
    };
    if should_free {
        let mut tbl = PTY_TABLE.lock_irqsave();
        if let Some(slot) = tbl.slots.get_mut(id as usize) {
            if slot.as_ref().is_some_and(|p| Arc::ptr_eq(p, pair)) {
                *slot = None;
            }
        }
    }
}

pub struct PtyMasterObject {
    id: u32,
    pair: Arc<SpinLock<PtyInner>>,
}

impl Drop for PtyMasterObject {
    fn drop(&mut self) {
        {
            let mut inner = self.pair.lock_irqsave();
            inner.master_open = inner.master_open.saturating_sub(1);
        }
        maybe_release_slot(self.id, &self.pair);
    }
}

impl KernelObject for PtyMasterObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Console
    }

    fn poll_status(&self) -> (bool, bool) {
        let inner = self.pair.lock_irqsave();
        let readable = !inner.s2m.is_empty() || inner.slave_open == 0;
        let writable = !inner.m2s.is_full();
        (readable, writable)
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        self.read_with_mode(buf, false)
    }

    fn read_with_mode(&self, buf: &mut [u8], nonblock: bool) -> Result<usize, KernelError> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            {
                let mut inner = self.pair.lock_irqsave();
                if !inner.s2m.is_empty() {
                    return Ok(inner.s2m.pop_slice(buf));
                }
                if inner.slave_open == 0 {
                    return Ok(0);
                }
            }
            if nonblock {
                return Err(KernelError::WouldBlock);
            }
            task::yield_now();
        }
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        self.write_with_mode(buf, false)
    }

    fn write_with_mode(&self, buf: &[u8], nonblock: bool) -> Result<usize, KernelError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut inner = self.pair.lock_irqsave();
        let echo = inner.mode.echo;
        let raw = inner.mode.raw;

        if raw {
            let n = inner.m2s.push_slice(buf);
            if n == 0 {
                if inner.slave_open == 0 {
                    return Err(KernelError::BrokenPipe);
                }
                if nonblock {
                    return Err(KernelError::WouldBlock);
                }
                return Ok(0);
            }
            if echo {
                let _ = inner.s2m.push_slice(&buf[..n]);
            }
            return Ok(n);
        }

        // Cooked canonical line discipline on master -> slave writes.
        for &b in buf {
            match b {
                0x7f | 0x08 => {
                    if inner.line_buf.pop().is_some() && echo {
                        let _ = inner.s2m.push_slice(b"\x08 \x08");
                    }
                }
                b'\r' | b'\n' => {
                    if echo {
                        let _ = inner.s2m.push(b'\n');
                    }
                    let pending: Vec<u8> = inner.line_buf.drain(..).collect();
                    let _ = inner.m2s.push_slice(&pending);
                    let _ = inner.m2s.push(b'\n');
                }
                _ => {
                    if inner.line_buf.len() < PTY_BUF_CAP / 2 {
                        inner.line_buf.push(b);
                        if echo {
                            let _ = inner.s2m.push(b);
                        }
                    }
                }
            }
        }
        Ok(buf.len())
    }

    fn console_mode(&self) -> Result<ConsoleMode, KernelError> {
        Ok(self.pair.lock_irqsave().mode)
    }

    fn set_console_mode(&self, mode: ConsoleMode) -> Result<(), KernelError> {
        self.pair.lock_irqsave().mode = mode;
        Ok(())
    }

    fn console_size(&self) -> Result<(u16, u16), KernelError> {
        let inner = self.pair.lock_irqsave();
        Ok((inner.cols, inner.rows))
    }

    fn set_console_size(&self, cols: u16, rows: u16) -> Result<(), KernelError> {
        let mut inner = self.pair.lock_irqsave();
        inner.cols = cols;
        inner.rows = rows;
        Ok(())
    }

    fn pty_id(&self) -> Result<u32, KernelError> {
        Ok(self.id)
    }

    fn pty_set_locked(&self, locked: bool) -> Result<(), KernelError> {
        self.pair.lock_irqsave().locked = locked;
        Ok(())
    }

    fn meta(&self) -> ObjectMeta {
        ObjectMeta {
            kind: ObjectKind::Console,
            size: 0,
        }
    }
}

pub struct PtySlaveObject {
    id: u32,
    pair: Arc<SpinLock<PtyInner>>,
}

impl Drop for PtySlaveObject {
    fn drop(&mut self) {
        {
            let mut inner = self.pair.lock_irqsave();
            inner.slave_open = inner.slave_open.saturating_sub(1);
        }
        maybe_release_slot(self.id, &self.pair);
    }
}

impl KernelObject for PtySlaveObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Console
    }

    fn poll_status(&self) -> (bool, bool) {
        let inner = self.pair.lock_irqsave();
        let readable = !inner.m2s.is_empty() || inner.master_open == 0;
        let writable = !inner.s2m.is_full();
        (readable, writable)
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        self.read_with_mode(buf, false)
    }

    fn read_with_mode(&self, buf: &mut [u8], nonblock: bool) -> Result<usize, KernelError> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            {
                let mut inner = self.pair.lock_irqsave();
                if !inner.m2s.is_empty() {
                    return Ok(inner.m2s.pop_slice(buf));
                }
                if inner.master_open == 0 {
                    return Ok(0);
                }
            }
            if nonblock {
                return Err(KernelError::WouldBlock);
            }
            task::yield_now();
        }
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        self.write_with_mode(buf, false)
    }

    fn write_with_mode(&self, buf: &[u8], nonblock: bool) -> Result<usize, KernelError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut inner = self.pair.lock_irqsave();
        if inner.master_open == 0 {
            return Err(KernelError::BrokenPipe);
        }
        let n = inner.s2m.push_slice(buf);
        if n == 0 && nonblock {
            return Err(KernelError::WouldBlock);
        }
        Ok(n)
    }

    fn console_mode(&self) -> Result<ConsoleMode, KernelError> {
        Ok(self.pair.lock_irqsave().mode)
    }

    fn set_console_mode(&self, mode: ConsoleMode) -> Result<(), KernelError> {
        self.pair.lock_irqsave().mode = mode;
        Ok(())
    }

    fn console_size(&self) -> Result<(u16, u16), KernelError> {
        let inner = self.pair.lock_irqsave();
        Ok((inner.cols, inner.rows))
    }

    fn set_console_size(&self, cols: u16, rows: u16) -> Result<(), KernelError> {
        let mut inner = self.pair.lock_irqsave();
        inner.cols = cols;
        inner.rows = rows;
        Ok(())
    }

    fn pty_id(&self) -> Result<u32, KernelError> {
        Ok(self.id)
    }

    fn meta(&self) -> ObjectMeta {
        ObjectMeta {
            kind: ObjectKind::Console,
            size: 0,
        }
    }
}

/// Allocates a new locked PTY pair and returns its master handle (`/dev/ptmx`).
pub fn allocate_pty() -> Result<Arc<dyn KernelObject>, KernelError> {
    let mut tbl = PTY_TABLE.lock_irqsave();
    for (idx, slot) in tbl.slots.iter_mut().enumerate() {
        if slot.is_none() {
            let pair = Arc::new(SpinLock::new(PtyInner::new()));
            *slot = Some(Arc::clone(&pair));
            return Ok(Arc::new(PtyMasterObject {
                id: idx as u32,
                pair,
            }));
        }
    }
    Err(KernelError::OutOfMemory)
}

/// Opens an unlocked PTY slave endpoint (`/dev/pts/<id>`).
pub fn open_pty_slave(id: u32) -> Result<Arc<dyn KernelObject>, KernelError> {
    let pair = {
        let tbl = PTY_TABLE.lock_irqsave();
        tbl.slots
            .get(id as usize)
            .and_then(|s| s.as_ref().map(Arc::clone))
            .ok_or(KernelError::NotFound)?
    };
    {
        let mut inner = pair.lock_irqsave();
        if inner.locked {
            return Err(KernelError::PermissionDenied);
        }
        inner.slave_open = inner.slave_open.saturating_add(1);
    }
    Ok(Arc::new(PtySlaveObject { id, pair }))
}

/// Returns IDs of all currently allocated PTY pairs (for `/dev/pts` directory listing).
pub fn list_active_ptys() -> Vec<u32> {
    let tbl = PTY_TABLE.lock_irqsave();
    let mut ids = Vec::new();
    for (idx, slot) in tbl.slots.iter().enumerate() {
        if slot.is_some() {
            ids.push(idx as u32);
        }
    }
    ids
}
