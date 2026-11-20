use super::*;
use std::sync::mpsc;

#[test]
fn compilation_is_pending_until_worker_finishes_and_waiters_share_the_result() {
    let entry = Arc::new(Compilation::new());
    let (started, running) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let caller = std::thread::current().id();
    entry.enqueue(move || {
        started.send(std::thread::current().id()).unwrap();
        released.recv().unwrap();
        Ok(42)
    });
    assert_ne!(running.recv().unwrap(), caller);
    assert!(matches!(entry.get(false), Err(GpuError::PipelineNotReady)));
    let waiter = entry.clone();
    let waiting = std::thread::spawn(move || waiter.get(true).unwrap());
    release.send(()).unwrap();
    assert_eq!(waiting.join().unwrap(), 42);
    assert_eq!(entry.get(false).unwrap(), 42);
}

#[test]
fn failure_and_panics_wake_waiters_and_leave_worker_usable() {
    let failed = Arc::new(Compilation::<u32>::new());
    failed.enqueue(|| Err(GpuError::Command("bad shader".into())));
    assert!(
        failed
            .get(true)
            .unwrap_err()
            .to_string()
            .contains("bad shader")
    );
    assert!(
        failed
            .get(false)
            .unwrap_err()
            .to_string()
            .contains("bad shader")
    );
    let panicked = Arc::new(Compilation::<u32>::new());
    let core = Arc::new(Mutex::new(crate::pipeline_cache::Core::default()));
    core.lock().unwrap().statistics.queued = 1;
    let weak = Arc::downgrade(&core);
    panicked.enqueue(move || {
        let _timing = crate::pipeline_cache::CompileTiming::new(weak, true);
        panic!("driver panic")
    });
    assert!(
        panicked
            .get(true)
            .unwrap_err()
            .to_string()
            .contains("panicked")
    );
    assert_eq!(
        core.lock().unwrap().statistics.queued,
        0,
        "a driver panic must finish queue accounting and wake readiness waiters"
    );
    let next = Arc::new(Compilation::new());
    next.enqueue(|| Ok(7));
    assert_eq!(next.get(true).unwrap(), 7);
}
