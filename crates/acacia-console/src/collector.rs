use std::{
    cell::Cell,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    task::Waker,
};

use crossbeam_channel::{Receiver, Sender, unbounded};

use crate::entry::LogEntry;

thread_local! {
    static EVENT_SUPPRESSION_DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// Thread-local guard marking every [`LogEntry`] sent through a
/// [`LogCollectorSender`] on this thread until drop as originating from a
/// `ConsoleEntryReceived` handler. Entries sent from other threads are
/// unaffected.
pub struct SuppressedLogScope;

impl SuppressedLogScope {
    pub fn enter() -> Self {
        EVENT_SUPPRESSION_DEPTH.with(|depth| depth.set(depth.get().saturating_add(1)));
        Self
    }
}

impl Drop for SuppressedLogScope {
    fn drop(&mut self) {
        EVENT_SUPPRESSION_DEPTH.with(|depth| depth.set(depth.get().saturating_sub(1)));
    }
}

fn is_thread_log_suppressed() -> bool {
    EVENT_SUPPRESSION_DEPTH.with(|depth| depth.get() > 0)
}

/// One log entry drained from a [`LogCollectorReceiver`] together with whether
/// its sending thread was inside a [`SuppressedLogScope`] at send time.
#[derive(Debug, Clone)]
pub struct CollectedLogEntry {
    pub entry: LogEntry,
    pub suppress_event: bool,
}

/// Who hears that entries wait in the channel. Both halves share it.
#[derive(Default)]
struct Listener {
    waker: Mutex<Option<Waker>>,
    // Every write is a swap. A swap reads the write before it, so a drain
    // that clears the flag comes after the send whose telling it clears, and
    // takes that entry.
    told: AtomicBool,
}

impl Listener {
    /// Wake the waker, unless it was told since the last drain.
    fn tell(&self) {
        if self.told.swap(true, Ordering::SeqCst) {
            return;
        }
        let waker = self.waker.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Have the next entry that waits told again.
    fn forget(&self) {
        self.told.swap(false, Ordering::SeqCst);
    }
}

/// Sending half of the log collector channel. Clone-able, Send + Sync.
#[derive(Clone)]
pub struct LogCollectorSender {
    tx: Sender<CollectedLogEntry>,
    listener: Arc<Listener>,
}

impl LogCollectorSender {
    pub fn send(&self, entry: LogEntry) {
        let collected = CollectedLogEntry {
            entry,
            suppress_event: is_thread_log_suppressed(),
        };
        if self.tx.send(collected).is_ok() {
            self.listener.tell();
        }
    }
}

/// Receiving half of the log collector channel.
pub struct LogCollectorReceiver {
    rx: Receiver<CollectedLogEntry>,
    listener: Arc<Listener>,
}

impl LogCollectorReceiver {
    /// Drain up to `max` entries from the channel. Returns entries drained.
    pub fn drain(&self, max: usize) -> Vec<LogEntry> {
        self.drain_collected(max)
            .into_iter()
            .map(|collected| collected.entry)
            .collect()
    }

    /// Drain up to `max` entries together with their send-time suppression flag.
    pub fn drain_collected(&self, max: usize) -> Vec<CollectedLogEntry> {
        self.listener.forget();
        let mut entries = Vec::new();
        for _ in 0..max {
            match self.rx.try_recv() {
                Ok(entry) => entries.push(entry),
                Err(_) => break,
            }
        }
        self.tell_of_waiting();
        entries
    }

    /// Wake `waker` when entries wait to be drained, so its owner can sleep
    /// instead of draining on a timer. It is woken once for what waits, and
    /// again after a drain for the entries that drain left or that came since.
    ///
    /// A wake can arrive while the owner drains. The owner drains again for
    /// it, as for any wake: an entry sent during that drain may be the one it
    /// tells of, and nothing wakes the owner for that entry a second time.
    pub fn set_waker(&self, waker: Waker) {
        *self.listener.waker.lock().unwrap_or_else(PoisonError::into_inner) = Some(waker);
        self.listener.forget();
        self.tell_of_waiting();
    }

    fn tell_of_waiting(&self) {
        if !self.rx.is_empty() {
            self.listener.tell();
        }
    }

    /// Return the number of messages currently pending in the channel.
    pub fn pending_count(&self) -> usize {
        self.rx.len()
    }

    /// Check if the sender side has been dropped.
    pub fn is_disconnected(&self) -> bool {
        self.rx.is_empty() && {
            // Try a non-blocking recv to check if disconnected
            matches!(self.rx.try_recv(), Err(crossbeam_channel::TryRecvError::Disconnected))
        }
    }
}

/// An unbounded MPSC log collector channel.
pub struct LogCollector;

impl LogCollector {
    /// Create a new sender/receiver pair.
    pub fn channel() -> (LogCollectorSender, LogCollectorReceiver) {
        let (tx, rx) = unbounded();
        let listener = Arc::new(Listener::default());
        (
            LogCollectorSender {
                tx,
                listener: listener.clone(),
            },
            LogCollectorReceiver { rx, listener },
        )
    }
}

#[cfg(test)]
#[path = "tests/collector/mod.rs"]
mod tests;
