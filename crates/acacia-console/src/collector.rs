use crossbeam_channel::{Receiver, Sender, unbounded};

use crate::entry::LogEntry;

/// Sending half of the log collector channel. Clone-able, Send + Sync.
#[derive(Clone)]
pub struct LogCollectorSender {
    tx: Sender<LogEntry>,
}

impl LogCollectorSender {
    pub fn send(&self, entry: LogEntry) {
        let _ = self.tx.send(entry);
    }
}

/// Receiving half of the log collector channel.
pub struct LogCollectorReceiver {
    rx: Receiver<LogEntry>,
}

impl LogCollectorReceiver {
    /// Drain up to `max` entries from the channel. Returns entries drained.
    pub fn drain(&self, max: usize) -> Vec<LogEntry> {
        let mut entries = Vec::new();
        for _ in 0..max {
            match self.rx.try_recv() {
                Ok(entry) => entries.push(entry),
                Err(_) => break,
            }
        }
        entries
    }

    /// Return the number of messages currently pending in the channel.
    pub fn pending_count(&self) -> usize {
        self.rx.len()
    }

    /// Check if the sender side has been dropped.
    pub fn is_disconnected(&self) -> bool {
        self.rx.is_empty() && {
            // Try a non-blocking recv to check if disconnected
            matches!(
                self.rx.try_recv(),
                Err(crossbeam_channel::TryRecvError::Disconnected)
            )
        }
    }
}

/// A lock-free MPSC log collector channel.
pub struct LogCollector;

impl LogCollector {
    /// Create a new sender/receiver pair.
    pub fn channel() -> (LogCollectorSender, LogCollectorReceiver) {
        let (tx, rx) = unbounded();
        (LogCollectorSender { tx }, LogCollectorReceiver { rx })
    }
}

#[cfg(test)]
#[path = "tests/collector/mod.rs"]
mod tests;
