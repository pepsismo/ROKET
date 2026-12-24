use alloc::collections::VecDeque;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::drivers::serial;
use crate::error::KernelError;
use crate::sync::spinlock::SpinLock;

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
}

/// Kernel console stream backed by `COM1`.
pub struct ConsoleObject;

impl KernelObject for ConsoleObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Console
    }

    fn poll_status(&self) -> (bool, bool) {
        (false, true)
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            let byte_opt = serial::COM1
                .lock_irqsave()
                .try_read_byte()
                .or_else(crate::drivers::keyboard::try_read_byte);
            if let Some(raw) = byte_opt {
                let ch = if raw == b'\r' { b'\n' } else { raw };
                // Echo printable characters and newlines (backspace is echoed by the shell
                // only when the input buffer is non-empty, protecting the prompt).
                if ch == b'\n' || (0x20..=0x7E).contains(&ch) {
                    {
                        let mut port = serial::COM1.lock_irqsave();
                        if ch == b'\n' {
                            port.write_byte(b'\r');
                        }
                        port.write_byte(ch);
                    }
                    crate::drivers::fb_console::write_bytes(&[ch]);
                }
                buf[0] = ch;
                return Ok(1);
            }
            crate::task::yield_now();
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
}

/// Waitable synchronization event (manual-reset by default).
pub struct EventObject {
    signaled: AtomicBool,
}

impl EventObject {
    pub const fn new(initial: bool) -> Self {
        Self {
            signaled: AtomicBool::new(initial),
        }
    }

    pub fn signal(&self) {
        self.signaled.store(true, Ordering::Release);
    }

    pub fn reset(&self) {
        self.signaled.store(false, Ordering::Release);
    }
}

impl KernelObject for EventObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Event
    }

    fn is_signaled(&self) -> bool {
        self.signaled.load(Ordering::Acquire)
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

#[derive(Clone)]
struct HandleEntry {
    object: Arc<dyn KernelObject>,
    rights: Rights,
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
        if min_slot >= self.max_handles {
            return Err(KernelError::OutOfMemory);
        }
        if self.entries.len() < min_slot {
            self.entries.resize(min_slot, None);
        }
        for (idx, slot) in self.entries.iter_mut().enumerate().skip(min_slot) {
            if slot.is_none() {
                *slot = Some(HandleEntry { object, rights });
                return Ok(HandleId(idx as u32));
            }
        }
        if self.entries.len() >= self.max_handles {
            return Err(KernelError::OutOfMemory);
        }
        let idx = self.entries.len();
        self.entries.push(Some(HandleEntry { object, rights }));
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
        let idx = handle.0 as usize;
        if idx >= self.max_handles {
            return Err(KernelError::BadHandle);
        }
        if idx >= self.entries.len() {
            self.entries.resize(idx + 1, None);
        }
        self.entries[idx] = Some(HandleEntry { object, rights });
        Ok(())
    }

    /// Looks up a handle and verifies that it holds all `required` capability rights.
    pub fn get(
        &self,
        handle: HandleId,
        required: Rights,
    ) -> Result<Arc<dyn KernelObject>, KernelError> {
        let entry = self
            .entries
            .get(handle.0 as usize)
            .and_then(|opt| opt.as_ref())
            .ok_or(KernelError::BadHandle)?;
        if !entry.rights.contains(required) {
            return Err(KernelError::PermissionDenied);
        }
        Ok(Arc::clone(&entry.object))
    }

    /// Duplicates an existing handle into the lowest free slot, narrowing its
    /// rights by `rights_mask`.
    pub fn duplicate(
        &mut self,
        handle: HandleId,
        rights_mask: Rights,
    ) -> Result<HandleId, KernelError> {
        let (object, rights) = {
            let entry = self
                .entries
                .get(handle.0 as usize)
                .and_then(|opt| opt.as_ref())
                .ok_or(KernelError::BadHandle)?;
            if !entry.rights.contains(Rights::DUP) {
                return Err(KernelError::PermissionDenied);
            }
            (Arc::clone(&entry.object), entry.rights.intersection(rights_mask))
        };
        self.insert_lowest(object, rights)
    }

    /// Duplicates `old` onto an explicit target handle slot `new`.
    pub fn duplicate_to(&mut self, old: HandleId, new: HandleId) -> Result<(), KernelError> {
        let (object, rights) = {
            let entry = self
                .entries
                .get(old.0 as usize)
                .and_then(|opt| opt.as_ref())
                .ok_or(KernelError::BadHandle)?;
            if !entry.rights.contains(Rights::DUP) {
                return Err(KernelError::PermissionDenied);
            }
            (Arc::clone(&entry.object), entry.rights)
        };
        if old == new {
            return Ok(());
        }
        self.insert_at(new, object, rights)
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
