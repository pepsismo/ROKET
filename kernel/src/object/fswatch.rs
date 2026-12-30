use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;

use crate::error::KernelError;
use crate::object::{KernelObject, ObjectKind};
use crate::sync::spinlock::SpinLock;

/// Neutral filesystem watch event bits (aligned with standard notify masks).
pub const FS_EVENT_MODIFY: u32 = 0x0000_0002;
pub const FS_EVENT_MOVED_TO: u32 = 0x0000_0080;
pub const FS_EVENT_CREATE: u32 = 0x0000_0100;
pub const FS_EVENT_DELETE: u32 = 0x0000_0200;

const MAX_WATCH_EVENTS: usize = 64;

static FS_WATCHERS: SpinLock<Vec<Weak<FsWatchObject>>> = SpinLock::new(Vec::new());

struct FsWatchState {
    next_wd: i32,
    watches: Vec<(i32, String, u32)>,
    events: VecDeque<(i32, u32, String)>,
}

/// Neutral filesystem watch queue object (backs Linux `inotify`).
pub struct FsWatchObject {
    state: SpinLock<FsWatchState>,
}

impl FsWatchObject {
    pub fn new() -> Arc<Self> {
        let obj = Arc::new(Self {
            state: SpinLock::new(FsWatchState {
                next_wd: 1,
                watches: Vec::new(),
                events: VecDeque::new(),
            }),
        });
        FS_WATCHERS.lock_irqsave().push(Arc::downgrade(&obj));
        obj
    }

    fn enqueue(&self, path: &str, parent: &str, base: &str, mask: u32) {
        let mut st = self.state.lock_irqsave();
        let mut pending: Vec<(i32, u32, String)> = Vec::new();
        for (wd, watched, wmask) in &st.watches {
            if (*wmask & mask) == 0 {
                continue;
            }
            if watched == path {
                pending.push((*wd, mask, String::new()));
            } else if watched == parent {
                pending.push((*wd, mask, String::from(base)));
            }
        }
        for ev in pending {
            if st.events.len() >= MAX_WATCH_EVENTS {
                let _ = st.events.pop_front();
            }
            st.events.push_back(ev);
        }
    }
}

fn split_parent_base(path: &str) -> (&str, &str) {
    let trimmed = if path.len() > 1 {
        path.trim_end_matches('/')
    } else {
        path
    };
    match trimmed.rfind('/') {
        Some(0) => ("/", &trimmed[1..]),
        Some(idx) => (&trimmed[..idx], &trimmed[idx + 1..]),
        None => ("/", trimmed),
    }
}

/// Broadcasts a neutral VFS mutation event to all registered `FsWatchObject` instances.
pub fn notify(path: &str, mask: u32) {
    let (parent, base) = split_parent_base(path);
    let mut watchers = FS_WATCHERS.lock_irqsave();
    let live: Vec<Arc<FsWatchObject>> = watchers.iter().filter_map(Weak::upgrade).collect();
    watchers.retain(|w| w.strong_count() > 0);
    drop(watchers);
    for w in live {
        w.enqueue(path, parent, base, mask);
    }
}

impl KernelObject for FsWatchObject {
    fn kind(&self) -> ObjectKind {
        ObjectKind::FsWatch
    }

    fn poll_status(&self) -> (bool, bool) {
        let st = self.state.lock_irqsave();
        (!st.events.is_empty(), false)
    }

    fn is_signaled(&self) -> bool {
        let st = self.state.lock_irqsave();
        !st.events.is_empty()
    }

    fn fswatch_add(&self, path: &str, mask: u32) -> Result<i32, KernelError> {
        let norm = if path.len() > 1 {
            path.trim_end_matches('/')
        } else {
            path
        };
        let mut st = self.state.lock_irqsave();
        if let Some((wd, _, existing_mask)) = st.watches.iter_mut().find(|(_, p, _)| p == norm) {
            *existing_mask |= mask;
            return Ok(*wd);
        }
        let wd = st.next_wd;
        st.next_wd = st.next_wd.saturating_add(1);
        st.watches.push((wd, String::from(norm), mask));
        Ok(wd)
    }

    fn fswatch_rm(&self, wd: i32) -> Result<(), KernelError> {
        let mut st = self.state.lock_irqsave();
        if let Some(idx) = st.watches.iter().position(|(id, _, _)| *id == wd) {
            st.watches.remove(idx);
            Ok(())
        } else {
            Err(KernelError::InvalidArgument)
        }
    }

    fn fswatch_pop(&self) -> Result<Option<(i32, u32, String)>, KernelError> {
        let mut st = self.state.lock_irqsave();
        Ok(st.events.pop_front())
    }
}
