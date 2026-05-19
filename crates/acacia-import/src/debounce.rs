use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Collects file change events and coalesces duplicates within a time window.
pub struct EventDebouncer {
    pending: HashSet<PathBuf>,
    last_event: Option<Instant>,
    window: Duration,
}

impl EventDebouncer {
    pub fn new(window: Duration) -> Self {
        Self {
            pending: HashSet::new(),
            last_event: None,
            window,
        }
    }

    /// Record a changed path.
    pub fn push(&mut self, path: PathBuf) {
        self.pending.insert(path);
        self.last_event = Some(Instant::now());
    }

    /// Check if the debounce window has elapsed since the last event.
    /// Returns the batch of paths if ready, or None if still collecting.
    pub fn drain_if_ready(&mut self) -> Option<Vec<PathBuf>> {
        if let Some(last) = self.last_event {
            if last.elapsed() >= self.window && !self.pending.is_empty() {
                self.last_event = None;
                return Some(self.pending.drain().collect());
            }
        }
        None
    }

    /// Returns true if there are pending events.
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_duplicate_paths() {
        let mut d = EventDebouncer::new(Duration::from_millis(0));
        d.push(PathBuf::from("/a.png"));
        d.push(PathBuf::from("/a.png"));
        d.push(PathBuf::from("/b.png"));
        let batch = d.drain_if_ready().unwrap();
        assert_eq!(batch.len(), 2);
    }

    #[test]
    fn empty_drain_returns_none() {
        let mut d = EventDebouncer::new(Duration::from_millis(100));
        assert!(d.drain_if_ready().is_none());
    }

    #[test]
    fn within_window_returns_none() {
        let mut d = EventDebouncer::new(Duration::from_secs(10));
        d.push(PathBuf::from("/a.png"));
        assert!(d.drain_if_ready().is_none());
    }

    #[test]
    fn has_pending_reflects_state() {
        let mut d = EventDebouncer::new(Duration::from_millis(0));
        assert!(!d.has_pending());
        d.push(PathBuf::from("/a.png"));
        assert!(d.has_pending());
        let _ = d.drain_if_ready();
        assert!(!d.has_pending());
    }

    #[test]
    fn drain_clears_pending() {
        let mut d = EventDebouncer::new(Duration::from_millis(0));
        d.push(PathBuf::from("/x.txt"));
        let batch = d.drain_if_ready().unwrap();
        assert_eq!(batch.len(), 1);
        assert!(d.drain_if_ready().is_none());
    }
}
