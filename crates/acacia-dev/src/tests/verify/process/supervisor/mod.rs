use std::sync::{mpsc, Arc};
use std::thread;

use super::*;

#[test]
fn process_capacity_honors_requests_within_the_registry_limit() {
    assert_eq!(process_capacity(NonZeroUsize::new(4)), 4);
    assert_eq!(
        process_capacity(NonZeroUsize::new(PROCESS_REGISTRY_CAPACITY + 1)),
        PROCESS_REGISTRY_CAPACITY
    );
    assert!((1..=PROCESS_REGISTRY_CAPACITY).contains(&process_capacity(None)));
}

fn wait_for_queued_waiters(supervisor: &ProcessSupervisor, expected: u64) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while supervisor.queued_waiters() != expected {
        assert!(
            Instant::now() < deadline,
            "process supervisor did not enqueue {expected} waiter(s)"
        );
        thread::yield_now();
    }
}

#[test]
fn process_supervisor_admits_capacity_before_queueing() {
    let supervisor = Arc::new(ProcessSupervisor::new(2));
    let first = supervisor.acquire().unwrap();
    let second = supervisor.acquire().unwrap();
    let waiter_supervisor = Arc::clone(&supervisor);
    let (acquired_tx, acquired_rx) = mpsc::channel();
    let waiter = thread::spawn(move || {
        let _slot = waiter_supervisor.acquire().unwrap();
        acquired_tx.send(()).unwrap();
    });
    wait_for_queued_waiters(&supervisor, 1);
    assert!(acquired_rx.try_recv().is_err());

    drop(first);
    acquired_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(second);
    waiter.join().unwrap();
}

#[test]
fn process_supervisor_serves_queued_waiters_fifo_at_capacity() {
    let supervisor = Arc::new(ProcessSupervisor::new(2));
    let first = supervisor.acquire().unwrap();
    let second = supervisor.acquire().unwrap();
    let (acquired_tx, acquired_rx) = mpsc::channel();
    let mut waiters = Vec::new();

    for expected in 0..6 {
        let waiter_supervisor = Arc::clone(&supervisor);
        let acquired_tx = acquired_tx.clone();
        waiters.push(thread::spawn(move || {
            let _slot = waiter_supervisor.acquire().unwrap();
            acquired_tx.send(expected).unwrap();
        }));
        wait_for_queued_waiters(&supervisor, expected + 1);
    }
    drop(acquired_tx);
    drop(first);

    for expected in 0..6 {
        assert_eq!(
            acquired_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            expected
        );
    }
    drop(second);
    for waiter in waiters {
        waiter.join().unwrap();
    }
}

#[test]
fn process_supervisor_taint_wakes_waiters_while_siblings_release() {
    let supervisor = Arc::new(ProcessSupervisor::new(2));
    let mut failing = supervisor.acquire().unwrap();
    let sibling = supervisor.acquire().unwrap();
    let waiter_supervisor = Arc::clone(&supervisor);
    let (result_tx, result_rx) = mpsc::channel();
    let waiter = thread::spawn(move || {
        let result = waiter_supervisor
            .acquire()
            .map(|_| ())
            .map_err(|error| error.to_string());
        result_tx.send(result).unwrap();
    });
    wait_for_queued_waiters(&supervisor, 1);

    failing.taint(&io::Error::other("test cleanup proof failed"));
    let error = result_rx
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .unwrap_err();
    assert!(error.contains("tainted"), "{error}");
    assert!(error.contains("test cleanup proof failed"), "{error}");
    drop(sibling);
    waiter.join().unwrap();
    let later_error = supervisor
        .acquire()
        .err()
        .expect("tainted supervisor must reject later acquisitions");
    assert!(later_error.to_string().contains("tainted"));
}
