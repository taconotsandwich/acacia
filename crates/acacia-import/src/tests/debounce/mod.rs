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
