use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use super::RecordingResources;

struct DropFlag(Arc<AtomicBool>);

impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[test]
fn retain_external_keeps_guard_alive_until_retire() {
    let dropped = Arc::new(AtomicBool::new(false));
    let mut resources = RecordingResources::default();
    let guard = Arc::new(DropFlag(Arc::clone(&dropped)));
    resources.retain_external(guard);
    assert!(!dropped.load(Ordering::Acquire));

    let staging = resources.retire();
    assert!(staging.is_empty());
    assert!(dropped.load(Ordering::Acquire));
}
