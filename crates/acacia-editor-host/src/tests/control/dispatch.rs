use super::*;
use std::cell::Cell;

#[test]
fn expired_queued_request_never_executes() {
    let mut queued = None;
    let response = dispatch_request("edit", &AtomicBool::new(false), Duration::ZERO, |request| {
        queued = Some(request);
        Ok(())
    });
    assert!(response.contains("queued request cancelled"));
    queued
        .unwrap()
        .execute(|_| panic!("an expired edit must not run"));
}

#[test]
fn shutdown_cancels_work_already_in_the_native_queue() {
    let stop = AtomicBool::new(false);
    let mut queued = None;
    let response = dispatch_request("edit", &stop, Duration::from_secs(10), |request| {
        queued = Some(request);
        stop.store(true, Ordering::SeqCst);
        Ok(())
    });
    assert!(response.contains("shutting down"));
    queued
        .unwrap()
        .execute(|_| panic!("shutdown must discard queued edits"));
}

#[test]
fn dispatch_returns_the_owner_threads_response() {
    let ran = Cell::new(false);
    let response = dispatch_request(
        "request",
        &AtomicBool::new(false),
        Duration::from_secs(10),
        |request| {
            request.execute(|line| {
                ran.set(true);
                format!("reply to {line}")
            });
            Ok(())
        },
    );
    assert!(ran.get());
    assert_eq!(response, "reply to request");
}

#[test]
fn owner_thread_checks_deadline_before_claiming_work() {
    let (tx, _rx) = mpsc::sync_channel(1);
    let state = Arc::new(AtomicU8::new(PENDING));
    QueuedRequest {
        line: "edit".into(),
        deadline: Instant::now(),
        state: Arc::clone(&state),
        reply: tx,
    }
    .execute(|_| panic!("expired before transport noticed"));
    assert_eq!(state.load(Ordering::SeqCst), CANCELLED);
}

#[test]
fn post_failure_cancels_a_request_retained_by_the_adapter() {
    let mut queued = None;
    let response = dispatch_request(
        "edit",
        &AtomicBool::new(false),
        Duration::from_secs(10),
        |request| {
            queued = Some(request);
            Err("event loop unavailable".into())
        },
    );
    assert!(response.contains("event loop unavailable"));
    queued
        .unwrap()
        .execute(|_| panic!("failed posting must cancel the edit"));
}
