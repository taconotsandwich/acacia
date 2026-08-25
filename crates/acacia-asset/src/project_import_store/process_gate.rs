use alloc::sync::Arc;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::thread::ThreadId;

use crate::AssetRegistryError;

static GATES: OnceLock<Mutex<HashMap<PathBuf, Arc<GateState>>>> = OnceLock::new();

pub(super) struct GateState {
    counts: Mutex<Counts>,
    changed: Condvar,
}

#[derive(Default)]
struct Counts {
    readers: HashMap<ThreadId, usize>,
    writer: Option<ThreadId>,
    #[cfg(test)]
    waiting_readers: usize,
    #[cfg(test)]
    waiting_writers: usize,
}

pub(super) struct GateReadGuard {
    gate: Arc<GateState>,
    owner: ThreadId,
}

pub(super) struct GateWriteGuard {
    gate: Arc<GateState>,
    owner: ThreadId,
}

pub(super) fn gate_for_root(root: &Path) -> Arc<GateState> {
    let mut gates = GATES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    Arc::clone(
        gates
            .entry(root.to_path_buf())
            .or_insert_with(|| Arc::new(GateState::new())),
    )
}

impl GateState {
    fn new() -> Self {
        Self {
            counts: Mutex::new(Counts::default()),
            changed: Condvar::new(),
        }
    }

    pub(super) fn read(
        self: &Arc<Self>,
        lock_path: &Path,
    ) -> Result<GateReadGuard, AssetRegistryError> {
        let current = std::thread::current().id();
        let mut counts = self.lock_counts();
        if counts.writer == Some(current) {
            return Err(AssetRegistryError::ImportWriteFenceBusy {
                path: lock_path.to_path_buf(),
            });
        }
        if let Some(depth) = counts.readers.get_mut(&current) {
            *depth += 1;
            return Ok(GateReadGuard {
                gate: Arc::clone(self),
                owner: current,
            });
        }
        if counts.writer.is_some() {
            #[cfg(test)]
            {
                counts.waiting_readers += 1;
                self.changed.notify_all();
            }
            while counts.writer.is_some() {
                counts = self.wait(counts);
            }
            #[cfg(test)]
            {
                counts.waiting_readers -= 1;
            }
        }
        counts.readers.insert(current, 1);
        Ok(GateReadGuard {
            gate: Arc::clone(self),
            owner: current,
        })
    }

    pub(super) fn write(
        self: &Arc<Self>,
        lock_path: &Path,
    ) -> Result<GateWriteGuard, AssetRegistryError> {
        let current = std::thread::current().id();
        let mut counts = self.lock_counts();
        if counts.writer == Some(current) || counts.readers.contains_key(&current) {
            return Err(AssetRegistryError::ImportWriteFenceBusy {
                path: lock_path.to_path_buf(),
            });
        }
        if counts.writer.is_some() || !counts.readers.is_empty() {
            #[cfg(test)]
            {
                counts.waiting_writers += 1;
                self.changed.notify_all();
            }
            while counts.writer.is_some() || !counts.readers.is_empty() {
                counts = self.wait(counts);
            }
            #[cfg(test)]
            {
                counts.waiting_writers -= 1;
            }
        }
        counts.writer = Some(current);
        Ok(GateWriteGuard {
            gate: Arc::clone(self),
            owner: current,
        })
    }

    fn lock_counts(&self) -> MutexGuard<'_, Counts> {
        self.counts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn wait<'a>(&self, counts: MutexGuard<'a, Counts>) -> MutexGuard<'a, Counts> {
        self.changed
            .wait(counts)
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Drop for GateReadGuard {
    fn drop(&mut self) {
        let mut counts = self.gate.lock_counts();
        let remove = {
            let depth = counts
                .readers
                .get_mut(&self.owner)
                .expect("gate reader guard owner is registered");
            *depth -= 1;
            *depth == 0
        };
        if remove {
            counts.readers.remove(&self.owner);
        }
        self.gate.changed.notify_all();
    }
}

impl Drop for GateWriteGuard {
    fn drop(&mut self) {
        let mut counts = self.gate.lock_counts();
        debug_assert_eq!(counts.writer, Some(self.owner));
        counts.writer = None;
        self.gate.changed.notify_all();
    }
}

#[cfg(test)]
#[derive(Clone, Copy)]
pub(super) enum WaiterKind {
    Reader,
    Writer,
}

#[cfg(test)]
pub(super) fn wait_for_waiter(root: &Path, kind: WaiterKind) {
    use core::time::Duration;

    let gate = gate_for_root(root);
    let counts = gate.lock_counts();
    let (_counts, timeout) = gate
        .changed
        .wait_timeout_while(counts, Duration::from_secs(10), |counts| match kind {
            WaiterKind::Reader => counts.waiting_readers == 0,
            WaiterKind::Writer => counts.waiting_writers == 0,
        })
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert!(
        !timeout.timed_out(),
        "same-process store contender did not block"
    );
}
