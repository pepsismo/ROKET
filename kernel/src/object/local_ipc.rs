//! ABI-neutral local stream IPC endpoints supporting named bind/listen/accept/connect,
//! unnamed pairs, and ancillary handle (capability) passing.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::error::KernelError;
use crate::object::{KernelObject, ObjectKind, ObjectMeta};
use crate::sync::spinlock::SpinLock;
use crate::task;

const MAX_STREAM_BYTES: usize = 8192;
const MAX_STREAM_HANDLES: usize = 16;

struct StreamBuf {
    bytes: VecDeque<u8>,
    handles: VecDeque<Arc<dyn KernelObject>>,
    closed_write: bool,
}

impl StreamBuf {
    const fn new() -> Self {
        Self {
            bytes: VecDeque::new(),
            handles: VecDeque::new(),
            closed_write: false,
        }
    }
}

struct ListenerInner {
    backlog: usize,
    queue: VecDeque<Arc<LocalEndpointObject>>,
}

static LOCAL_LISTENERS: SpinLock<Vec<(String, Arc<SpinLock<ListenerInner>>)>> =
    SpinLock::new(Vec::new());

fn register_listener(path: String, inner: Arc<SpinLock<ListenerInner>>) {
    let mut reg = LOCAL_LISTENERS.lock_irqsave();
    if let Some((_, existing)) = reg.iter_mut().find(|(p, _)| *p == path) {
        *existing = inner;
    } else {
        reg.push((path, inner));
    }
}

fn unregister_listener(path: &str, inner: &Arc<SpinLock<ListenerInner>>) {
    let mut reg = LOCAL_LISTENERS.lock_irqsave();
    if let Some(idx) = reg
        .iter()
        .position(|(p, l)| p == path && Arc::ptr_eq(l, inner))
    {
        reg.remove(idx);
    }
}

fn lookup_listener(path: &str) -> Option<Arc<SpinLock<ListenerInner>>> {
    let reg = LOCAL_LISTENERS.lock_irqsave();
    reg.iter()
        .find(|(p, _)| p == path)
        .map(|(_, l)| Arc::clone(l))
}

enum EndpointState {
    Unbound {
        bound_path: Option<String>,
    },
    Listening {
        path: String,
        inner: Arc<SpinLock<ListenerInner>>,
    },
    Connected {
        rx: Arc<SpinLock<StreamBuf>>,
        tx: Arc<SpinLock<StreamBuf>>,
    },
}

pub struct LocalEndpointObject {
    state: SpinLock<EndpointState>,
}

impl Drop for LocalEndpointObject {
    fn drop(&mut self) {
        let mut st = self.state.lock_irqsave();
        match &*st {
            EndpointState::Connected { tx, .. } => {
                tx.lock_irqsave().closed_write = true;
            }
            EndpointState::Listening { path, inner } => {
                unregister_listener(path, inner);
            }
            EndpointState::Unbound { .. } => {}
        }
        *st = EndpointState::Unbound { bound_path: None };
    }
}

impl LocalEndpointObject {
    pub fn new_unbound() -> Arc<Self> {
        Arc::new(Self {
            state: SpinLock::new(EndpointState::Unbound { bound_path: None }),
        })
    }

    pub fn new_pair() -> (Arc<Self>, Arc<Self>) {
        let a_to_b = Arc::new(SpinLock::new(StreamBuf::new()));
        let b_to_a = Arc::new(SpinLock::new(StreamBuf::new()));
        let ep_a = Arc::new(Self {
            state: SpinLock::new(EndpointState::Connected {
                rx: Arc::clone(&b_to_a),
                tx: Arc::clone(&a_to_b),
            }),
        });
        let ep_b = Arc::new(Self {
            state: SpinLock::new(EndpointState::Connected {
                rx: a_to_b,
                tx: b_to_a,
            }),
        });
        (ep_a, ep_b)
    }

    pub fn bind_path(&self, path: &str) -> Result<(), KernelError> {
        if path.is_empty() {
            return Err(KernelError::InvalidArgument);
        }
        let mut st = self.state.lock_irqsave();
        match &mut *st {
            EndpointState::Unbound { bound_path } => {
                *bound_path = Some(String::from(path));
                Ok(())
            }
            _ => Err(KernelError::InvalidArgument),
        }
    }

    pub fn listen(&self, backlog: usize) -> Result<(), KernelError> {
        let mut st = self.state.lock_irqsave();
        let path = match &*st {
            EndpointState::Unbound {
                bound_path: Some(p),
            } => p.clone(),
            EndpointState::Listening { .. } => return Ok(()),
            _ => return Err(KernelError::InvalidArgument),
        };
        let inner = Arc::new(SpinLock::new(ListenerInner {
            backlog: backlog.clamp(1, 32),
            queue: VecDeque::new(),
        }));
        register_listener(path.clone(), Arc::clone(&inner));
        *st = EndpointState::Listening { path, inner };
        Ok(())
    }

    pub fn accept(&self, nonblock: bool) -> Result<Arc<Self>, KernelError> {
        let inner = {
            let st = self.state.lock_irqsave();
            match &*st {
                EndpointState::Listening { inner, .. } => Arc::clone(inner),
                _ => return Err(KernelError::InvalidArgument),
            }
        };
        loop {
            if let Some(ep) = inner.lock_irqsave().queue.pop_front() {
                return Ok(ep);
            }
            if nonblock {
                return Err(KernelError::WouldBlock);
            }
            task::yield_now();
        }
    }

    pub fn connect_path(&self, path: &str) -> Result<(), KernelError> {
        let listener = lookup_listener(path).ok_or(KernelError::NotFound)?;
        let (client_ep, server_ep) = Self::new_pair();
        {
            let mut l = listener.lock_irqsave();
            if l.queue.len() >= l.backlog {
                return Err(KernelError::Busy);
            }
            l.queue.push_back(server_ep);
        }
        let new_state = {
            let c_st = client_ep.state.lock_irqsave();
            match &*c_st {
                EndpointState::Connected { rx, tx } => EndpointState::Connected {
                    rx: Arc::clone(rx),
                    tx: Arc::clone(tx),
                },
                _ => return Err(KernelError::IoError),
            }
        };
        *self.state.lock_irqsave() = new_state;
        // Prevent `client_ep`'s Drop from marking our shared `tx` closed.
        *client_ep.state.lock_irqsave() = EndpointState::Unbound { bound_path: None };
        Ok(())
    }

    pub fn send_with_handles(
        &self,
        data: &[u8],
        handles: &[Arc<dyn KernelObject>],
    ) -> Result<usize, KernelError> {
        let tx = {
            let st = self.state.lock_irqsave();
            match &*st {
                EndpointState::Connected { tx, .. } => Arc::clone(tx),
                _ => return Err(KernelError::NotConnected),
            }
        };
        let mut buf = tx.lock_irqsave();
        if buf.closed_write {
            return Err(KernelError::BrokenPipe);
        }
        if buf.handles.len() + handles.len() > MAX_STREAM_HANDLES {
            return Err(KernelError::WouldBlock);
        }
        let avail = MAX_STREAM_BYTES.saturating_sub(buf.bytes.len());
        let to_copy = data.len().min(avail);
        if to_copy == 0 && !data.is_empty() && handles.is_empty() {
            return Err(KernelError::WouldBlock);
        }
        for &b in &data[..to_copy] {
            buf.bytes.push_back(b);
        }
        for h in handles {
            buf.handles.push_back(Arc::clone(h));
        }
        Ok(to_copy)
    }

    pub fn recv_with_handles(
        &self,
        out: &mut [u8],
        max_handles: usize,
        nonblock: bool,
    ) -> Result<(usize, Vec<Arc<dyn KernelObject>>), KernelError> {
        let rx = {
            let st = self.state.lock_irqsave();
            match &*st {
                EndpointState::Connected { rx, .. } => Arc::clone(rx),
                _ => return Err(KernelError::NotConnected),
            }
        };
        loop {
            {
                let mut buf = rx.lock_irqsave();
                if !buf.bytes.is_empty() || !buf.handles.is_empty() {
                    let mut n = 0usize;
                    for slot in out.iter_mut() {
                        let Some(b) = buf.bytes.pop_front() else {
                            break;
                        };
                        *slot = b;
                        n += 1;
                    }
                    let mut h_out = Vec::new();
                    while h_out.len() < max_handles {
                        let Some(h) = buf.handles.pop_front() else {
                            break;
                        };
                        h_out.push(h);
                    }
                    return Ok((n, h_out));
                }
                if buf.closed_write {
                    return Ok((0, Vec::new()));
                }
            }
            if nonblock {
                return Err(KernelError::WouldBlock);
            }
            task::yield_now();
        }
    }
}

impl KernelObject for LocalEndpointObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Socket
    }

    fn as_local_endpoint(&self) -> Option<&LocalEndpointObject> {
        Some(self)
    }

    fn poll_status(&self) -> (bool, bool) {
        let st = self.state.lock_irqsave();
        match &*st {
            EndpointState::Unbound { .. } => (false, false),
            EndpointState::Listening { inner, .. } => (!inner.lock_irqsave().queue.is_empty(), true),
            EndpointState::Connected { rx, tx } => {
                let r = rx.lock_irqsave();
                let readable = !r.bytes.is_empty() || !r.handles.is_empty() || r.closed_write;
                drop(r);
                let w = tx.lock_irqsave();
                let writable = !w.closed_write && w.bytes.len() < MAX_STREAM_BYTES;
                (readable, writable)
            }
        }
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, KernelError> {
        self.read_with_mode(buf, false)
    }

    fn read_with_mode(&self, buf: &mut [u8], nonblock: bool) -> Result<usize, KernelError> {
        let (n, _) = self.recv_with_handles(buf, 0, nonblock)?;
        Ok(n)
    }

    fn write(&self, buf: &[u8]) -> Result<usize, KernelError> {
        self.write_with_mode(buf, false)
    }

    fn write_with_mode(&self, buf: &[u8], _nonblock: bool) -> Result<usize, KernelError> {
        self.send_with_handles(buf, &[])
    }

    fn meta(&self) -> ObjectMeta {
        ObjectMeta {
            kind: ObjectKind::Socket,
            size: 0,
        }
    }
}
