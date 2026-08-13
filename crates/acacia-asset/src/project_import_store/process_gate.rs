use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};

static GATES: OnceLock<Mutex<HashMap<PathBuf, Arc<GateState>>>> = OnceLock::new();

pub(super) struct GateState {
    counts: Mutex<Counts>,
    changed: Condvar,
}

#[derive(Default)]
struct Counts {
    readers: usize,
    writer: bool,
    #[cfg(test)]
    waiting_readers: usize,
    #[cfg(test)]
    waiting_writers: usize,
}

pub(super) struct GateReadGuard {
    gate: Arc<GateState>,
}

pub(super) struct GateWriteGuard {
    gate: Arc<GateState>,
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

    pub(super) fn read(self: &Arc<Self>) -> GateReadGuard {
        let mut counts = self.lock_counts();
        if counts.writer {
            #[cfg(test)]
            {
                counts.waiting_readers += 1;
                self.changed.notify_all();
            }
            while counts.writer {
                counts = self.wait(counts);
            }
            #[cfg(test)]
            {
                counts.waiting_readers -= 1;
            }
        }
        counts.readers += 1;
        GateReadGuard {
            gate: Arc::clone(self),
        }
    }

    pub(super) fn write(self: &Arc<Self>) -> GateWriteGuard {
        let mut counts = self.lock_counts();
        if counts.writer || counts.readers > 0 {
            #[cfg(test)]
            {
                counts.waiting_writers += 1;
                self.changed.notify_all();
            }
            while counts.writer || counts.readers > 0 {
                counts = self.wait(counts);
            }
            #[cfg(test)]
            {
                counts.waiting_writers -= 1;
            }
        }
        counts.writer = true;
        GateWriteGuard {
            gate: Arc::clone(self),
        }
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
        counts.readers -= 1;
        self.gate.changed.notify_all();
    }
}

impl Drop for GateWriteGuard {
    fn drop(&mut self) {
        let mut counts = self.gate.lock_counts();
        counts.writer = false;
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
    use std::time::Duration;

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
