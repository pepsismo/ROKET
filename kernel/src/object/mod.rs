use alloc::collections::VecDeque;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::drivers::serial;
use crate::error::KernelError;
use crate::sync::spinlock::SpinLock;

pub mod fswatch;
pub mod local_ipc;
pub mod memfd;
pub mod pty;
pub mod timer;

/// Neutral handle index inside a process's `ObjectTable`.
///
/// Subsystems apply their own numbering policy on top of `HandleId` (e.g.
/// direct 0..N POSIX FDs, or `handle >> 2` with pseudo-handle filtering).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct HandleId(pub u32);

/// Capability rights attached to each handle entry.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rights(u32);

impl Rights {
    pub const READ: Self = Self(1 << 0);
    pub const WRITE: Self = Self(1 << 1);
    pub const WAIT: Self = Self(1 << 2);
    pub const DUP: Self = Self(1 << 3);
    pub const CLOSE: Self = Self(1 << 4);
    #[allow(dead_code)]
    pub const EXECUTE: Self = Self(1 << 5);

    pub const ALL: Self = Self(0x3F);

    #[inline]
    pub const fn contains(self, required: Self) -> bool {
        (self.0 & required.0) == required.0
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[inline]
    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }
}

impl core::ops::BitOr for Rights {
    type Output = Self;

    #[inline]
    fn bitor(self, rhs: Self) -> Self::Output {
        self.union(rhs)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ObjectKind {
    Console,
    Pipe,
    Event,
    File,
    Directory,
    Section,
    Process,
    Thread,
    Socket,
    EventCounter,
    IoMux,
    Timer,
    FsWatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeekFrom {
    Start(u64),
    Current(i64),
    End(i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectMeta {
    pub kind: ObjectKind,
    pub size: u64,
}

/// ABI-agnostic kernel object interface stored in `ObjectTable`.
pub trait KernelObject: Send + Sync {
    fn kind(&self) -> ObjectKind;

    fn read(&self, _buf: &mut [u8]) -> Result<usize, KernelError> {
        Err(KernelError::NotSupported)
    }

    fn write(&self, _buf: &[u8]) -> Result<usize, KernelError> {
        Err(KernelError::NotSupported)
    }

    fn seek(&self, _pos: SeekFrom) -> Result<u64, KernelError> {
        Err(KernelError::NotSupported)
    }

    /// Positional read at `offset` without reading or mutating the stream cursor.
    fn pread(&self, _offset: u64, _buf: &mut [u8]) -> Result<usize, KernelError> {
        Err(KernelError::NotSupported)
    }

    /// Positional write at `offset` without reading or mutating the stream cursor.
    fn pwrite(&self, _offset: u64, _buf: &[u8]) -> Result<usize, KernelError> {
        Err(KernelError::NotSupported)
    }

    /// Reports whether the underlying backing file/section permits shared writes.
    fn is_writable_file(&self) -> bool {
        false
    }

    /// Returns borrowed physical frames `[page_offset .. page_offset + page_count)` for
    /// zero-copy `MAP_SHARED` device mappings (such as `/dev/fb0`), or `None` for regular files.
    fn device_frames(
        &self,
        _page_offset: usize,
        _page_count: usize,
    ) -> Option<alloc::vec::Vec<crate::mm::PhysAddr>> {
        None
    }

    /// Flushes/synchronizes a memory-mapped device after userland writes (`msync` / `munmap` / exit).
    fn sync_device(&self) -> Result<(), KernelError> {
        Ok(())
    }

    fn truncate(&self, _new_len: u64) -> Result<(), KernelError> {
        Err(KernelError::InvalidArgument)
    }

    /// Datagram sockets: binds a local port (`0` = ephemeral).
    fn bind_port(&self, _port: u16) -> Result<(), KernelError> {
        Err(KernelError::NotSupported)
    }

    /// Stream/datagram sockets: connects to remote `ip:port`.
    fn connect_remote(&self, _ip: [u8; 4], _port: u16) -> Result<(), KernelError> {
        Err(KernelError::NotSupported)
    }

    /// Stream sockets: transitions a bound TCP socket into passive listening mode.
    fn listen_stream(&self, _backlog: usize) -> Result<(), KernelError> {
        Err(KernelError::NotSupported)
    }

    /// Stream sockets: dequeues an established incoming TCP connection `(client_obj, peer_ip, peer_port)`.
    fn accept_stream(
        &self,
        _nonblock: bool,
    ) -> Result<(Arc<dyn KernelObject>, [u8; 4], u16), KernelError> {
        Err(KernelError::NotSupported)
    }

    /// Datagram/stream sockets: sends `data` to `ip:port` (or connected peer).
    fn send_to(&self, _ip: [u8; 4], _port: u16, _data: &[u8]) -> Result<usize, KernelError> {
        Err(KernelError::NotSupported)
    }

    /// Datagram sockets: receives one datagram, returning `(len, src_ip, src_port)`.
    fn recv_from(&self, _buf: &mut [u8]) -> Result<(usize, [u8; 4], u16), KernelError> {
        Err(KernelError::NotSupported)
    }

    /// Sockets: returns the local `(ip, port)`.
    fn local_addr(&self) -> Result<([u8; 4], u16), KernelError> {
        Err(KernelError::NotSupported)
    }

    /// Sockets: returns the connected peer `(ip, port)`.
    fn peer_addr(&self) -> Result<([u8; 4], u16), KernelError> {
        Err(KernelError::NotSupported)
    }

    /// Sockets: shuts down `0=read`, `1=write`, `2=both` directions.
    fn shutdown(&self, _how: u8) -> Result<(), KernelError> {
        Err(KernelError::NotSupported)
    }

    fn meta(&self) -> ObjectMeta {
        ObjectMeta {
            kind: self.kind(),
            size: 0,
        }
    }

    /// Reads the next directory entry `(name, is_dir)` for directory objects.
    fn next_dir_entry(&self) -> Result<Option<(alloc::string::String, bool)>, KernelError> {
        Err(KernelError::NotSupported)
    }

    fn is_signaled(&self) -> bool {
        false
    }

    /// Returns `(readable, writable)` non-blocking readiness for `poll`/`select`.
    fn poll_status(&self) -> (bool, bool) {
        (true, true)
    }

    fn read_with_mode(&self, buf: &mut [u8], _nonblock: bool) -> Result<usize, KernelError> {
        self.read(buf)
    }

    fn write_with_mode(&self, buf: &[u8], _nonblock: bool) -> Result<usize, KernelError> {
        self.write(buf)
    }

    fn as_event(&self) -> Option<&EventObject> {
        None
    }

    fn as_section(&self) -> Option<&SectionObject> {
        None
    }

    fn as_io_mux(&self) -> Option<&IoMuxObject> {
        None
    }

    fn as_local_endpoint(&self) -> Option<&local_ipc::LocalEndpointObject> {
        None
    }

    /// Neutral console primitives (cooked/raw + window size in cells).
    /// Personalities translate their ABI structs (termios, winsize) onto these.
    fn console_mode(&self) -> Result<crate::drivers::keyboard::ConsoleMode, KernelError> {
        Err(KernelError::NotSupported)
    }

    fn set_console_mode(
        &self,
        _mode: crate::drivers::keyboard::ConsoleMode,
    ) -> Result<(), KernelError> {
        Err(KernelError::NotSupported)
    }

    fn console_size(&self) -> Result<(u16, u16), KernelError> {
        Err(KernelError::NotSupported)
    }

    fn set_console_size(&self, _cols: u16, _rows: u16) -> Result<(), KernelError> {
        Err(KernelError::NotSupported)
    }

    fn pty_id(&self) -> Result<u32, KernelError> {
        Err(KernelError::NotSupported)
    }

    fn pty_set_locked(&self, _locked: bool) -> Result<(), KernelError> {
        Err(KernelError::NotSupported)
    }

    fn timer_set(
        &self,
        _abstime: bool,
        _value_ns: u64,
        _interval_ns: u64,
    ) -> Result<(u64, u64), KernelError> {
        Err(KernelError::NotSupported)
    }

    fn timer_get(&self) -> Result<(u64, u64), KernelError> {
        Err(KernelError::NotSupported)
    }

    fn fswatch_add(&self, _path: &str, _mask: u32) -> Result<i32, KernelError> {
        Err(KernelError::NotSupported)
    }

    fn fswatch_rm(&self, _wd: i32) -> Result<(), KernelError> {
        Err(KernelError::NotSupported)
    }

    fn fswatch_pop(&self) -> Result<Option<(i32, u32, alloc::string::String)>, KernelError> {
        Err(KernelError::NotSupported)
    }

    fn is_drm_card(&self) -> bool {
        false
    }

    fn as_drm_card(&self) -> Option<&crate::drivers::drm::DrmCardObject> {
        None
    }

    fn input_device_info(&self) -> Option<(alloc::string::String, bool)> {
        None
    }
}

/// Kernel console stream backed by `COM1`.
pub struct ConsoleObject;

impl ConsoleObject {
    fn read_byte_raw(&self) -> Option<u8> {
        serial::COM1
            .lock_irqsave()
            .try_read_byte()
            .or_else(crate::drivers::keyboard::try_read_byte)
    }
}

impl KernelObject for ConsoleObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Console
    }

    fn poll_status(&self) -> (bool, bool) {
        let readable = crate::drivers::keyboard::has_input()
            || serial::COM1.lock_irqsave().has_byte();
        (readable, true)
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        self.read_with_mode(buf, false)
    }

    fn read_with_mode(&self, buf: &mut [u8], nonblock: bool) -> Result<usize, KernelError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mode = crate::drivers::keyboard::console_get_mode();
        let mut filled = 0usize;
        let mut spins = 0u32;
        loop {
            // Serial bytes go through cooked echo unless raw; keyboard bytes
            // already honour the mode inside the driver.
            let byte_opt = self.read_byte_raw();
            if let Some(raw) = byte_opt {
                if !mode.raw && raw == 0x03 {
                    if mode.echo {
                        {
                            let mut port = serial::COM1.lock_irqsave();
                            port.write_byte(b'^');
                            port.write_byte(b'C');
                            port.write_byte(b'\r');
                            port.write_byte(b'\n');
                        }
                        crate::drivers::fb_console::write_bytes(b"^C\n");
                    }
                    crate::drivers::keyboard::clear_pending_input();
                    let fg = crate::task::foreground_pid();
                    if fg != 0 && crate::task::process_exists(crate::task::ProcessId(fg)) {
                        let _ = crate::task::queue_or_terminate_signal(
                            crate::task::ProcessId(fg),
                            2,
                            true,
                            130,
                        );
                    }
                    return Err(KernelError::Interrupted);
                }
                let ch = if mode.raw {
                    raw
                } else if raw == b'\r' {
                    b'\n'
                } else {
                    raw
                };
                if mode.echo && !mode.raw && (ch == b'\n' || (0x20..=0x7Eu8).contains(&ch)) {
                    {
                        let mut port = serial::COM1.lock_irqsave();
                        if ch == b'\n' {
                            port.write_byte(b'\r');
                        }
                        port.write_byte(ch);
                    }
                    crate::drivers::fb_console::write_bytes(&[ch]);
                }
                buf[filled] = ch;
                filled += 1;
                if filled == buf.len() {
                    return Ok(filled);
                }
                if mode.raw {
                    // Drain all remaining queued raw/escape bytes without blocking
                    // so multi-byte xterm sequences (e.g. `\x1b[A`, `\x1b[15~`) arrive intact.
                    while filled < buf.len() {
                        let Some(more) = self.read_byte_raw() else {
                            break;
                        };
                        buf[filled] = more;
                        filled += 1;
                    }
                    return Ok(filled);
                }
                return Ok(filled);
            }
            if filled > 0 {
                return Ok(filled);
            }
            if nonblock {
                return Err(KernelError::WouldBlock);
            }
            crate::task::park_or_yield_step(&mut spins);
        }
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        {
            let mut port = serial::COM1.lock_irqsave();
            for &b in buf {
                if b == b'\n' {
                    port.write_byte(b'\r');
                    port.write_byte(b'\n');
                } else if b == 0x08 {
                    port.write_byte(0x08);
                    port.write_byte(b' ');
                    port.write_byte(0x08);
                } else if b != 0x0C {
                    port.write_byte(b);
                }
            }
        }
        crate::drivers::fb_console::write_bytes(buf);
        Ok(buf.len())
    }

    fn console_mode(&self) -> Result<crate::drivers::keyboard::ConsoleMode, KernelError> {
        Ok(crate::drivers::keyboard::console_get_mode())
    }

    fn set_console_mode(
        &self,
        mode: crate::drivers::keyboard::ConsoleMode,
    ) -> Result<(), KernelError> {
        crate::drivers::keyboard::console_set_mode(mode);
        Ok(())
    }

    fn console_size(&self) -> Result<(u16, u16), KernelError> {
        Ok(crate::drivers::keyboard::console_size())
    }
}

/// Waitable synchronization event supporting both manual-reset and auto-reset modes.
pub struct EventObject {
    manual_reset: bool,
    signaled: AtomicBool,
}

impl EventObject {
    pub const fn new(initial: bool) -> Self {
        Self::with_mode(true, initial)
    }

    pub const fn with_mode(manual_reset: bool, initial: bool) -> Self {
        Self {
            manual_reset,
            signaled: AtomicBool::new(initial),
        }
    }

    pub fn signal(&self) {
        self.signaled.store(true, Ordering::Release);
    }

    pub fn reset(&self) {
        self.signaled.store(false, Ordering::Release);
    }

    /// Checks (and consumes, if auto-reset) the event's signaled state.
    pub fn try_consume(&self) -> bool {
        if self.manual_reset {
            self.signaled.load(Ordering::Acquire)
        } else {
            self.signaled
                .compare_exchange(true, false, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        }
    }

    /// Waits until the event becomes signaled (consuming it if auto-reset) or
    /// `timeout_ns` elapses.
    pub fn wait_timeout(&self, timeout_ns: Option<u64>) -> Result<(), KernelError> {
        if self.try_consume() {
            return Ok(());
        }
        if timeout_ns == Some(0) {
            return Err(KernelError::TimedOut);
        }
        let start = crate::arch::x86_64::idt::timer_ticks();
        let deadline = timeout_ns.map(|ns| start.saturating_add(ns.div_ceil(10_000_000).max(1)));
        let mut spins = 0u32;
        loop {
            if self.try_consume() {
                return Ok(());
            }
            if let Some(dl) = deadline
                && crate::arch::x86_64::idt::timer_ticks() >= dl
            {
                return if self.try_consume() {
                    Ok(())
                } else {
                    Err(KernelError::TimedOut)
                };
            }
            crate::task::park_or_yield_step(&mut spins);
        }
    }
}

impl KernelObject for EventObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Event
    }

    fn is_signaled(&self) -> bool {
        self.signaled.load(Ordering::Acquire)
    }

    fn as_event(&self) -> Option<&EventObject> {
        Some(self)
    }
}

struct PipeInner {
    capacity: usize,
    buffer: SpinLock<VecDeque<u8>>,
    readers: AtomicUsize,
    writers: AtomicUsize,
}

/// Read endpoint of an anonymous kernel pipe; dropping the last `Arc<PipeReadEnd>`
/// decrements `readers` to `0` so writers immediately receive `BrokenPipe`.
pub struct PipeReadEnd {
    inner: Arc<PipeInner>,
}

impl Drop for PipeReadEnd {
    fn drop(&mut self) {
        self.inner.readers.fetch_sub(1, Ordering::AcqRel);
    }
}

impl KernelObject for PipeReadEnd {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Pipe
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        self.read_with_mode(buf, false)
    }

    fn read_with_mode(&self, buf: &mut [u8], nonblock: bool) -> Result<usize, KernelError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut spins = 0u32;
        loop {
            {
                let mut queue = self.inner.buffer.lock_irqsave();
                if !queue.is_empty() {
                    let mut read_count = 0usize;
                    for slot in buf.iter_mut() {
                        match queue.pop_front() {
                            Some(byte) => {
                                *slot = byte;
                                read_count += 1;
                            }
                            None => break,
                        }
                    }
                    return Ok(read_count);
                }
                if self.inner.writers.load(Ordering::Acquire) == 0 {
                    return Ok(0);
                }
                if nonblock {
                    return Err(KernelError::WouldBlock);
                }
            }
            crate::task::park_or_yield_step(&mut spins);
        }
    }

    fn is_signaled(&self) -> bool {
        let q = self.inner.buffer.lock_irqsave();
        !q.is_empty() || self.inner.writers.load(Ordering::Acquire) == 0
    }

    fn poll_status(&self) -> (bool, bool) {
        let q = self.inner.buffer.lock_irqsave();
        (
            !q.is_empty() || self.inner.writers.load(Ordering::Acquire) == 0,
            false,
        )
    }
}

/// Write endpoint of an anonymous kernel pipe; dropping the last `Arc<PipeWriteEnd>`
/// decrements `writers` to `0` so readers observe true `EOF` (`Ok(0)`).
pub struct PipeWriteEnd {
    inner: Arc<PipeInner>,
}

impl Drop for PipeWriteEnd {
    fn drop(&mut self) {
        self.inner.writers.fetch_sub(1, Ordering::AcqRel);
    }
}

impl KernelObject for PipeWriteEnd {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Pipe
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        self.write_with_mode(buf, false)
    }

    fn write_with_mode(&self, buf: &[u8], nonblock: bool) -> Result<usize, KernelError> {
        if self.inner.readers.load(Ordering::Acquire) == 0 {
            return Err(KernelError::BrokenPipe);
        }
        if buf.is_empty() {
            return Ok(0);
        }
        if nonblock {
            let mut queue = self.inner.buffer.lock_irqsave();
            if self.inner.readers.load(Ordering::Acquire) == 0 {
                return Err(KernelError::BrokenPipe);
            }
            let avail = self.inner.capacity.saturating_sub(queue.len());
            if avail == 0 {
                return Err(KernelError::WouldBlock);
            }
            let to_write = buf.len().min(avail);
            for &b in &buf[..to_write] {
                queue.push_back(b);
            }
            return Ok(to_write);
        }

        let mut written = 0usize;
        let mut spins = 0u32;
        while written < buf.len() {
            {
                let mut queue = self.inner.buffer.lock_irqsave();
                if self.inner.readers.load(Ordering::Acquire) == 0 {
                    return Err(KernelError::BrokenPipe);
                }
                let avail = self.inner.capacity.saturating_sub(queue.len());
                if avail > 0 {
                    let step = (buf.len() - written).min(avail);
                    for &b in &buf[written..written + step] {
                        queue.push_back(b);
                    }
                    written += step;
                    if written == buf.len() {
                        return Ok(written);
                    }
                }
            }
            crate::task::park_or_yield_step(&mut spins);
        }
        Ok(written)
    }

    fn is_signaled(&self) -> bool {
        let q = self.inner.buffer.lock_irqsave();
        q.len() < self.inner.capacity || self.inner.readers.load(Ordering::Acquire) == 0
    }

    fn poll_status(&self) -> (bool, bool) {
        let q = self.inner.buffer.lock_irqsave();
        (
            false,
            q.len() < self.inner.capacity || self.inner.readers.load(Ordering::Acquire) == 0,
        )
    }
}

/// In-memory byte stream pipe for IPC and subsystem I/O redirection.
pub struct PipeObject {
    capacity: usize,
    buffer: SpinLock<VecDeque<u8>>,
}

impl PipeObject {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(64),
            buffer: SpinLock::new(VecDeque::new()),
        }
    }

    /// Creates a connected `(read_end, write_end)` anonymous pipe pair with
    /// independent RAII reader/writer reference counts.
    pub fn pair(capacity: usize) -> (Arc<dyn KernelObject>, Arc<dyn KernelObject>) {
        let inner = Arc::new(PipeInner {
            capacity: capacity.max(64),
            buffer: SpinLock::new(VecDeque::new()),
            readers: AtomicUsize::new(1),
            writers: AtomicUsize::new(1),
        });
        let read_end: Arc<dyn KernelObject> = Arc::new(PipeReadEnd {
            inner: Arc::clone(&inner),
        });
        let write_end: Arc<dyn KernelObject> = Arc::new(PipeWriteEnd { inner });
        (read_end, write_end)
    }
}

impl KernelObject for PipeObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Pipe
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut queue = self.buffer.lock_irqsave();
        if queue.is_empty() {
            return Err(KernelError::WouldBlock);
        }
        let mut read_count = 0;
        for slot in buf.iter_mut() {
            match queue.pop_front() {
                Some(byte) => {
                    *slot = byte;
                    read_count += 1;
                }
                None => break,
            }
        }
        Ok(read_count)
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut queue = self.buffer.lock_irqsave();
        let avail = self.capacity.saturating_sub(queue.len());
        if avail == 0 {
            return Err(KernelError::WouldBlock);
        }
        let to_write = buf.len().min(avail);
        for &b in &buf[..to_write] {
            queue.push_back(b);
        }
        Ok(to_write)
    }

    fn is_signaled(&self) -> bool {
        !self.buffer.lock_irqsave().is_empty()
    }

    fn poll_status(&self) -> (bool, bool) {
        let q = self.buffer.lock_irqsave();
        (!q.is_empty(), q.len() < self.capacity)
    }
}

/// ABI-agnostic 64-bit counter object (`eventfd` / semaphore notification primitive).
pub struct EventCounterObject {
    count: SpinLock<u64>,
    semaphore_mode: bool,
}

impl EventCounterObject {
    pub fn new(initval: u64, semaphore_mode: bool) -> Arc<Self> {
        Arc::new(Self {
            count: SpinLock::new(initval),
            semaphore_mode,
        })
    }
}

impl KernelObject for EventCounterObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::EventCounter
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        self.read_with_mode(buf, false)
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        self.write_with_mode(buf, false)
    }

    fn read_with_mode(&self, buf: &mut [u8], nonblock: bool) -> Result<usize, KernelError> {
        if buf.len() < 8 {
            return Err(KernelError::InvalidArgument);
        }
        loop {
            {
                let mut c = self.count.lock_irqsave();
                if *c > 0 {
                    let val = if self.semaphore_mode {
                        *c -= 1;
                        1u64
                    } else {
                        let v = *c;
                        *c = 0;
                        v
                    };
                    buf[..8].copy_from_slice(&val.to_le_bytes());
                    return Ok(8);
                }
            }
            if nonblock {
                return Err(KernelError::WouldBlock);
            }
            crate::task::yield_now();
        }
    }

    fn write_with_mode(&self, buf: &[u8], nonblock: bool) -> Result<usize, KernelError> {
        if buf.len() < 8 {
            return Err(KernelError::InvalidArgument);
        }
        let add = u64::from_le_bytes([
            buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7],
        ]);
        if add == u64::MAX {
            return Err(KernelError::InvalidArgument);
        }
        if add == 0 {
            return Ok(8);
        }
        let max_count = u64::MAX - 1;
        loop {
            {
                let mut c = self.count.lock_irqsave();
                if *c <= max_count - add {
                    *c += add;
                    return Ok(8);
                }
            }
            if nonblock {
                return Err(KernelError::WouldBlock);
            }
            crate::task::yield_now();
        }
    }

    fn is_signaled(&self) -> bool {
        *self.count.lock_irqsave() > 0
    }

    fn poll_status(&self) -> (bool, bool) {
        let c = *self.count.lock_irqsave();
        (c > 0, c < u64::MAX - 1)
    }
}

#[derive(Clone, Copy)]
pub struct MuxReadyItem {
    pub key: u64,
    pub filter_tag: i16,
    pub readable: bool,
    pub writable: bool,
    pub user_data: u64,
}

struct MuxWatchEntry {
    key: u64,
    filter_tag: i16,
    target: Option<Arc<dyn KernelObject>>,
    watch_read: bool,
    watch_write: bool,
    user_data: u64,
    oneshot: bool,
    remove_on_oneshot: bool,
    edge_triggered: bool,
    dispatch_disable: bool,
    enabled: bool,
    user_triggered: bool,
    last_ready_mask: u8,
}

/// ABI-agnostic I/O readiness multiplexer backing both Linux `epoll` and macOS `kqueue`.
pub struct IoMuxObject {
    watches: SpinLock<Vec<MuxWatchEntry>>,
}

impl IoMuxObject {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            watches: SpinLock::new(Vec::new()),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_or_update(
        &self,
        key: u64,
        filter_tag: i16,
        target: Option<Arc<dyn KernelObject>>,
        watch_read: bool,
        watch_write: bool,
        user_data: u64,
        oneshot: bool,
        remove_on_oneshot: bool,
        edge_triggered: bool,
        dispatch_disable: bool,
        enabled: bool,
        allow_replace: bool,
    ) -> Result<(), KernelError> {
        let mut list = self.watches.lock_irqsave();
        if let Some(existing) = list
            .iter_mut()
            .find(|w| w.key == key && w.filter_tag == filter_tag)
        {
            if !allow_replace {
                return Err(KernelError::AlreadyExists);
            }
            existing.target = target;
            existing.watch_read = watch_read;
            existing.watch_write = watch_write;
            existing.user_data = user_data;
            existing.oneshot = oneshot;
            existing.remove_on_oneshot = remove_on_oneshot;
            existing.edge_triggered = edge_triggered;
            existing.dispatch_disable = dispatch_disable;
            existing.enabled = enabled;
            existing.last_ready_mask = 0;
            return Ok(());
        }
        list.push(MuxWatchEntry {
            key,
            filter_tag,
            target,
            watch_read,
            watch_write,
            user_data,
            oneshot,
            remove_on_oneshot,
            edge_triggered,
            dispatch_disable,
            enabled,
            user_triggered: false,
            last_ready_mask: 0,
        });
        Ok(())
    }

    pub fn modify(
        &self,
        key: u64,
        filter_tag: i16,
        target: Option<Arc<dyn KernelObject>>,
        watch_read: bool,
        watch_write: bool,
        user_data: u64,
        oneshot: bool,
        edge_triggered: bool,
    ) -> Result<(), KernelError> {
        let mut list = self.watches.lock_irqsave();
        let Some(existing) = list
            .iter_mut()
            .find(|w| w.key == key && w.filter_tag == filter_tag)
        else {
            return Err(KernelError::NotFound);
        };
        if target.is_some() {
            existing.target = target;
        }
        existing.watch_read = watch_read;
        existing.watch_write = watch_write;
        existing.user_data = user_data;
        existing.oneshot = oneshot;
        existing.edge_triggered = edge_triggered;
        existing.enabled = true;
        existing.last_ready_mask = 0;
        Ok(())
    }

    pub fn set_enabled(&self, key: u64, filter_tag: i16, enabled: bool) -> Result<(), KernelError> {
        let mut list = self.watches.lock_irqsave();
        let Some(w) = list
            .iter_mut()
            .find(|w| w.key == key && w.filter_tag == filter_tag)
        else {
            return Err(KernelError::NotFound);
        };
        w.enabled = enabled;
        if enabled {
            w.last_ready_mask = 0;
        }
        Ok(())
    }

    pub fn trigger_user(
        &self,
        key: u64,
        filter_tag: i16,
        new_udata: Option<u64>,
    ) -> Result<(), KernelError> {
        let mut list = self.watches.lock_irqsave();
        let Some(w) = list
            .iter_mut()
            .find(|w| w.key == key && w.filter_tag == filter_tag)
        else {
            return Err(KernelError::NotFound);
        };
        w.user_triggered = true;
        if let Some(ud) = new_udata {
            w.user_data = ud;
        }
        Ok(())
    }

    pub fn remove(&self, key: u64, filter_tag: i16) -> Result<(), KernelError> {
        let mut list = self.watches.lock_irqsave();
        let Some(idx) = list
            .iter()
            .position(|w| w.key == key && w.filter_tag == filter_tag)
        else {
            return Err(KernelError::NotFound);
        };
        list.remove(idx);
        Ok(())
    }

    pub fn collect_ready(&self, out: &mut [MuxReadyItem]) -> usize {
        if out.is_empty() {
            return 0;
        }
        let mut list = self.watches.lock_irqsave();
        let mut count = 0usize;
        let mut i = 0usize;
        while i < list.len() && count < out.len() {
            if !list[i].enabled {
                i += 1;
                continue;
            }
            let (r, w, usr) = if let Some(ref obj) = list[i].target {
                let (pr, pw) = obj.poll_status();
                (pr && list[i].watch_read, pw && list[i].watch_write, false)
            } else {
                (false, false, list[i].user_triggered)
            };
            let cur_mask = (if r { 1 } else { 0 })
                | (if w { 2 } else { 0 })
                | (if usr { 4 } else { 0 });
            let fire = if list[i].edge_triggered {
                let new_bits = cur_mask & !list[i].last_ready_mask;
                list[i].last_ready_mask = cur_mask;
                new_bits != 0
            } else {
                list[i].last_ready_mask = cur_mask;
                cur_mask != 0
            };

            if fire {
                out[count] = MuxReadyItem {
                    key: list[i].key,
                    filter_tag: list[i].filter_tag,
                    readable: r,
                    writable: w,
                    user_data: list[i].user_data,
                };
                count += 1;
                if usr && (list[i].edge_triggered || list[i].oneshot || list[i].dispatch_disable) {
                    list[i].user_triggered = false;
                    list[i].last_ready_mask &= !4;
                }
                if list[i].oneshot && list[i].remove_on_oneshot {
                    list.remove(i);
                    continue;
                }
                if list[i].oneshot || list[i].dispatch_disable {
                    list[i].enabled = false;
                }
            }
            i += 1;
        }
        count
    }
}

impl KernelObject for IoMuxObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::IoMux
    }

    fn as_io_mux(&self) -> Option<&IoMuxObject> {
        Some(self)
    }

    fn poll_status(&self) -> (bool, bool) {
        let list = self.watches.lock_irqsave();
        let any_ready = list.iter().any(|w| {
            if !w.enabled {
                return false;
            }
            if let Some(ref obj) = w.target {
                let (pr, pw) = obj.poll_status();
                (pr && w.watch_read) || (pw && w.watch_write)
            } else {
                w.user_triggered
            }
        });
        (any_ready, false)
    }
}

/// Neutral open-file-description status bits shared across `dup` and `fork`.
pub struct HandleStatus;

impl HandleStatus {
    pub const NONBLOCK: u32 = 1 << 0;
    pub const APPEND: u32 = 1 << 1;
}

#[derive(Clone)]
struct HandleEntry {
    object: Arc<dyn KernelObject>,
    rights: Rights,
    cloexec: bool,
    status: Arc<AtomicU32>,
}

/// Neutral process handle object referencing a child/target `ProcessId`.
pub struct ProcessObject {
    pub pid: u64,
}

impl KernelObject for ProcessObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Process
    }

    fn meta(&self) -> ObjectMeta {
        ObjectMeta {
            kind: ObjectKind::Process,
            size: self.pid,
        }
    }
}

/// Neutral thread handle object referencing a `ThreadId` (waitable until exited).
pub struct ThreadObject {
    pub tid: u64,
}

impl KernelObject for ThreadObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Thread
    }

    fn meta(&self) -> ObjectMeta {
        ObjectMeta {
            kind: ObjectKind::Thread,
            size: self.tid,
        }
    }
}

enum SectionStorage {
    File(Arc<dyn KernelObject>),
    Pagefile(SpinLock<Vec<u8>>),
}

/// Neutral memory-mapping section object (`CreateFileMappingA` / shared buffer)
/// backed either by a VFS `FileObject` or an in-memory pagefile buffer.
pub struct SectionObject {
    storage: SectionStorage,
    max_size: usize,
    writable: bool,
}

impl SectionObject {
    pub fn new_file(file: Arc<dyn KernelObject>, max_size: usize, writable: bool) -> Self {
        Self {
            storage: SectionStorage::File(file),
            max_size,
            writable,
        }
    }

    pub fn new_pagefile(max_size: usize, writable: bool) -> Self {
        let mut buf = Vec::new();
        buf.resize(max_size, 0);
        Self {
            storage: SectionStorage::Pagefile(SpinLock::new(buf)),
            max_size,
            writable,
        }
    }

    pub const fn max_size(&self) -> usize {
        self.max_size
    }
}

impl KernelObject for SectionObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Section
    }

    fn pread(&self, offset: u64, buf: &mut [u8]) -> Result<usize, KernelError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let Ok(off) = usize::try_from(offset) else {
            return Ok(0);
        };
        if off >= self.max_size {
            return Ok(0);
        }
        let cap = buf.len().min(self.max_size - off);
        match &self.storage {
            SectionStorage::File(f) => f.pread(offset, &mut buf[..cap]),
            SectionStorage::Pagefile(lock) => {
                let data = lock.lock_irqsave();
                if off >= data.len() {
                    return Ok(0);
                }
                let n = cap.min(data.len() - off);
                buf[..n].copy_from_slice(&data[off..off + n]);
                Ok(n)
            }
        }
    }

    fn pwrite(&self, offset: u64, buf: &[u8]) -> Result<usize, KernelError> {
        if !self.writable {
            return Err(KernelError::PermissionDenied);
        }
        if buf.is_empty() {
            return Ok(0);
        }
        let off = usize::try_from(offset).map_err(|_| KernelError::InvalidArgument)?;
        if off >= self.max_size {
            return Ok(0);
        }
        let cap = buf.len().min(self.max_size - off);
        match &self.storage {
            SectionStorage::File(f) => f.pwrite(offset, &buf[..cap]),
            SectionStorage::Pagefile(lock) => {
                let mut data = lock.lock_irqsave();
                let end = off.checked_add(cap).ok_or(KernelError::OutOfMemory)?;
                if end > data.len() {
                    data.resize(end, 0);
                }
                data[off..end].copy_from_slice(&buf[..cap]);
                Ok(cap)
            }
        }
    }

    fn is_writable_file(&self) -> bool {
        self.writable
    }

    fn meta(&self) -> ObjectMeta {
        ObjectMeta {
            kind: ObjectKind::Section,
            size: self.max_size as u64,
        }
    }

    fn as_section(&self) -> Option<&SectionObject> {
        Some(self)
    }
}

/// Per-process unified handle / file-descriptor table.
#[derive(Clone)]
pub struct ObjectTable {
    entries: Vec<Option<HandleEntry>>,
    max_handles: usize,
}

impl ObjectTable {
    pub fn new(max_handles: usize) -> Self {
        Self {
            entries: Vec::new(),
            max_handles,
        }
    }

    /// Allocates the lowest available handle index (matching POSIX FD policy).
    pub fn insert_lowest(
        &mut self,
        object: Arc<dyn KernelObject>,
        rights: Rights,
    ) -> Result<HandleId, KernelError> {
        self.insert_from(0, object, rights)
    }

    /// Allocates the lowest available handle index `>= min_slot`.
    pub fn insert_from(
        &mut self,
        min_slot: usize,
        object: Arc<dyn KernelObject>,
        rights: Rights,
    ) -> Result<HandleId, KernelError> {
        self.insert_from_with_flags(min_slot, object, rights, false, 0)
    }

    /// Allocates the lowest available handle index `>= min_slot` with explicit
    /// `cloexec` descriptor flag and `status_bits` (`HandleStatus`).
    pub fn insert_from_with_flags(
        &mut self,
        min_slot: usize,
        object: Arc<dyn KernelObject>,
        rights: Rights,
        cloexec: bool,
        status_bits: u32,
    ) -> Result<HandleId, KernelError> {
        self.insert_entry_from(
            min_slot,
            HandleEntry {
                object,
                rights,
                cloexec,
                status: Arc::new(AtomicU32::new(status_bits)),
            },
        )
    }

    fn insert_entry_from(
        &mut self,
        min_slot: usize,
        entry: HandleEntry,
    ) -> Result<HandleId, KernelError> {
        if min_slot >= self.max_handles {
            return Err(KernelError::OutOfMemory);
        }
        if self.entries.len() < min_slot {
            self.entries.resize(min_slot, None);
        }
        for (idx, slot) in self.entries.iter_mut().enumerate().skip(min_slot) {
            if slot.is_none() {
                *slot = Some(entry);
                return Ok(HandleId(idx as u32));
            }
        }
        if self.entries.len() >= self.max_handles {
            return Err(KernelError::OutOfMemory);
        }
        let idx = self.entries.len();
        self.entries.push(Some(entry));
        Ok(HandleId(idx as u32))
    }

    /// Inserts an object at an explicit handle slot (e.g. standard streams 0/1/2).
    #[allow(dead_code)]
    pub fn insert_at(
        &mut self,
        handle: HandleId,
        object: Arc<dyn KernelObject>,
        rights: Rights,
    ) -> Result<(), KernelError> {
        self.insert_entry_at(
            handle,
            HandleEntry {
                object,
                rights,
                cloexec: false,
                status: Arc::new(AtomicU32::new(0)),
            },
        )
    }

    fn insert_entry_at(
        &mut self,
        handle: HandleId,
        entry: HandleEntry,
    ) -> Result<(), KernelError> {
        let idx = handle.0 as usize;
        if idx >= self.max_handles {
            return Err(KernelError::BadHandle);
        }
        if idx >= self.entries.len() {
            self.entries.resize(idx + 1, None);
        }
        self.entries[idx] = Some(entry);
        Ok(())
    }

    /// Looks up a handle and verifies that it holds all `required` capability rights.
    pub fn get(
        &self,
        handle: HandleId,
        required: Rights,
    ) -> Result<Arc<dyn KernelObject>, KernelError> {
        self.get_with_status(handle, required).map(|(obj, _)| obj)
    }

    /// Looks up a handle, returning both the object and its current `HandleStatus` bits.
    pub fn get_with_status(
        &self,
        handle: HandleId,
        required: Rights,
    ) -> Result<(Arc<dyn KernelObject>, u32), KernelError> {
        let entry = self
            .entries
            .get(handle.0 as usize)
            .and_then(|opt| opt.as_ref())
            .ok_or(KernelError::BadHandle)?;
        if !entry.rights.contains(required) {
            return Err(KernelError::PermissionDenied);
        }
        Ok((
            Arc::clone(&entry.object),
            entry.status.load(Ordering::Acquire),
        ))
    }

    /// Duplicates an existing handle into the lowest free slot, narrowing its
    /// rights by `rights_mask` and clearing `cloexec` per POSIX `dup`.
    pub fn duplicate(
        &mut self,
        handle: HandleId,
        rights_mask: Rights,
    ) -> Result<HandleId, KernelError> {
        self.duplicate_from(handle, 0, rights_mask, false)
    }

    /// Duplicates `handle` into the lowest free slot `>= min_slot`, sharing the
    /// underlying open-file-description `status` flags and setting `cloexec`.
    pub fn duplicate_from(
        &mut self,
        handle: HandleId,
        min_slot: usize,
        rights_mask: Rights,
        cloexec: bool,
    ) -> Result<HandleId, KernelError> {
        if min_slot >= self.max_handles {
            return Err(KernelError::InvalidArgument);
        }
        let dup_entry = {
            let entry = self
                .entries
                .get(handle.0 as usize)
                .and_then(|opt| opt.as_ref())
                .ok_or(KernelError::BadHandle)?;
            if !entry.rights.contains(Rights::DUP) {
                return Err(KernelError::PermissionDenied);
            }
            HandleEntry {
                object: Arc::clone(&entry.object),
                rights: entry.rights.intersection(rights_mask),
                cloexec,
                status: Arc::clone(&entry.status),
            }
        };
        self.insert_entry_from(min_slot, dup_entry)
    }

    /// Duplicates `old` onto an explicit target handle slot `new` (`cloexec = false`).
    pub fn duplicate_to(&mut self, old: HandleId, new: HandleId) -> Result<(), KernelError> {
        self.duplicate_to_with_flags(old, new, false)
    }

    /// Duplicates `old` onto an explicit target handle slot `new` with `cloexec`.
    pub fn duplicate_to_with_flags(
        &mut self,
        old: HandleId,
        new: HandleId,
        cloexec: bool,
    ) -> Result<(), KernelError> {
        let dup_entry = {
            let entry = self
                .entries
                .get(old.0 as usize)
                .and_then(|opt| opt.as_ref())
                .ok_or(KernelError::BadHandle)?;
            if !entry.rights.contains(Rights::DUP) {
                return Err(KernelError::PermissionDenied);
            }
            HandleEntry {
                object: Arc::clone(&entry.object),
                rights: entry.rights,
                cloexec,
                status: Arc::clone(&entry.status),
            }
        };
        if old == new {
            if let Some(Some(slot)) = self.entries.get_mut(old.0 as usize) {
                slot.cloexec = cloexec;
            }
            return Ok(());
        }
        self.insert_entry_at(new, dup_entry)
    }

    pub fn get_cloexec(&self, handle: HandleId) -> Result<bool, KernelError> {
        let entry = self
            .entries
            .get(handle.0 as usize)
            .and_then(|opt| opt.as_ref())
            .ok_or(KernelError::BadHandle)?;
        Ok(entry.cloexec)
    }

    pub fn set_cloexec(&mut self, handle: HandleId, cloexec: bool) -> Result<(), KernelError> {
        let entry = self
            .entries
            .get_mut(handle.0 as usize)
            .and_then(|opt| opt.as_mut())
            .ok_or(KernelError::BadHandle)?;
        entry.cloexec = cloexec;
        Ok(())
    }

    pub fn get_status_and_rights(&self, handle: HandleId) -> Result<(u32, Rights), KernelError> {
        let entry = self
            .entries
            .get(handle.0 as usize)
            .and_then(|opt| opt.as_ref())
            .ok_or(KernelError::BadHandle)?;
        Ok((entry.status.load(Ordering::Acquire), entry.rights))
    }

    pub fn set_status_bits(&self, handle: HandleId, bits: u32) -> Result<(), KernelError> {
        let entry = self
            .entries
            .get(handle.0 as usize)
            .and_then(|opt| opt.as_ref())
            .ok_or(KernelError::BadHandle)?;
        entry.status.store(bits, Ordering::Release);
        Ok(())
    }

    /// Closes all descriptors marked `cloexec` during `exec_replace_current`.
    pub fn close_cloexec(&mut self) {
        for slot in self.entries.iter_mut() {
            if slot.as_ref().is_some_and(|e| e.cloexec) {
                *slot = None;
            }
        }
    }

    /// Closes a handle if it carries `Rights::CLOSE`.
    pub fn close(&mut self, handle: HandleId) -> Result<(), KernelError> {
        let slot = self
            .entries
            .get_mut(handle.0 as usize)
            .ok_or(KernelError::BadHandle)?;
        let entry = slot.as_ref().ok_or(KernelError::BadHandle)?;
        if !entry.rights.contains(Rights::CLOSE) {
            return Err(KernelError::PermissionDenied);
        }
        *slot = None;
        Ok(())
    }
}
