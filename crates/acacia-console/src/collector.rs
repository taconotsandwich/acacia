use crossbeam_channel::{unbounded, Receiver, Sender};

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
mod tests {
    use super::*;
    use crate::entry::{LogEntry, LogLevel, LogSource};

    fn make_entry(msg: &str) -> LogEntry {
        LogEntry {
            id: 0,
            timestamp_ms: 0.0,
            frame_number: 0,
            level: LogLevel::Log,
            category: "Test".into(),
            message: msg.into(),
            source: LogSource::Engine,
            stack_trace: None,
            context_entity: None,
        }
    }

    #[test]
    fn send_and_drain() {
        let (tx, rx) = LogCollector::channel();
        tx.send(make_entry("a"));
        tx.send(make_entry("b"));
        tx.send(make_entry("c"));

        let entries = rx.drain(10);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].message, "a");
        assert_eq!(entries[2].message, "c");
    }

    #[test]
    fn drain_respects_max() {
        let (tx, rx) = LogCollector::channel();
        for i in 0..100 {
            tx.send(make_entry(&format!("msg {i}")));
        }

        let entries = rx.drain(10);
        assert_eq!(entries.len(), 10);

        // Remaining entries still in channel.
        let rest = rx.drain(1000);
        assert_eq!(rest.len(), 90);
    }

    #[test]
    fn drain_empty_channel() {
        let (_tx, rx) = LogCollector::channel();
        let entries = rx.drain(10);
        assert!(entries.is_empty());
    }

    #[test]
    fn sender_is_clone() {
        let (tx, rx) = LogCollector::channel();
        let tx2 = tx.clone();
        tx.send(make_entry("from tx"));
        tx2.send(make_entry("from tx2"));

        let entries = rx.drain(10);
        assert_eq!(entries.len(), 2);
    }
}
