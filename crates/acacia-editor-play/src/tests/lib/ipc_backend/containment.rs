use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use super::*;

#[test]
fn cancellation_interrupts_an_outstanding_answer_wait() {
    let child = write_child_script("cancel-hang", "#!/bin/sh\nread request\nexec sleep 30\n");
    let mut backend = IpcPlayBackend::spawn_with_timeout(&child, Duration::from_secs(20)).unwrap();
    let canceled = Arc::new(AtomicBool::new(false));
    backend.set_cancellation(Arc::clone(&canceled));
    let trigger = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        canceled.store(true, Ordering::Release);
    });
    let start = Instant::now();
    let failure = backend.step(1).unwrap_err();
    trigger.join().unwrap();
    assert!(failure.to_string().contains("canceled"), "{failure}");
    assert!(start.elapsed() < Duration::from_secs(2));
    let status = backend.shutdown().unwrap().unwrap();
    assert!(!status.success());
    std::fs::remove_dir_all(child.parent().unwrap()).unwrap();
}

#[test]
fn deadline_terminates_descendants_that_hold_the_answer_pipe() {
    let child = write_child_script(
        "descendant-hang",
        "#!/bin/sh\nsleep 30 &\nread request\nwait\n",
    );
    let backend = IpcPlayBackend::spawn_with_timeout(&child, Duration::from_millis(150)).unwrap();
    let start = Instant::now();
    let failure = backend.snapshot().unwrap_err();
    assert!(
        failure.to_string().contains("did not answer within 150 ms"),
        "{failure}"
    );
    assert!(!failure.to_string().contains("cleanup failed"), "{failure}");
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(!backend.shutdown().unwrap().unwrap().success());
    std::fs::remove_dir_all(child.parent().unwrap()).unwrap();
}

#[test]
fn a_blocked_request_write_is_bounded_by_the_same_deadline() {
    let child = write_child_script("blocked-write", "#!/bin/sh\nexec sleep 30\n");
    let mut backend =
        IpcPlayBackend::spawn_with_timeout(&child, Duration::from_millis(150)).unwrap();
    let start = Instant::now();
    let failure = backend.send_text(&"x".repeat(1024 * 1024)).unwrap_err();
    assert!(failure.to_string().contains("did not answer"), "{failure}");
    assert!(!failure.to_string().contains("cleanup failed"), "{failure}");
    assert!(start.elapsed() < Duration::from_secs(2));
    backend.shutdown().unwrap();
    std::fs::remove_dir_all(child.parent().unwrap()).unwrap();
}

#[test]
fn a_crashed_child_cannot_leave_descendants_holding_the_answer_pipe() {
    let child = write_child_script(
        "crashed-descendant",
        "#!/bin/sh\nsleep 30 &\nread request\nexit 7\n",
    );
    let backend = IpcPlayBackend::spawn_with_timeout(&child, Duration::from_secs(20)).unwrap();
    let start = Instant::now();
    let failure = backend.snapshot().unwrap_err();
    assert!(
        failure.to_string().contains("exited with status 7"),
        "{failure}"
    );
    assert!(!failure.to_string().contains("cleanup failed"), "{failure}");
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(backend.shutdown().unwrap().unwrap().code(), Some(7));
    std::fs::remove_dir_all(child.parent().unwrap()).unwrap();
}

#[test]
fn complete_malformed_response_retires_and_reaps_the_child_immediately() {
    let child = write_child_script(
        "malformed-alive",
        "#!/bin/sh\nread request\nprintf 'garbage\\n'\nexec sleep 30\n",
    );
    let backend = IpcPlayBackend::spawn(&child).unwrap();
    let failure = backend.snapshot().unwrap_err();
    assert!(
        failure.to_string().contains("not a response frame"),
        "{failure}"
    );
    assert!(
        failure.to_string().contains("killed by a signal"),
        "{failure}"
    );
    assert!(!backend.shutdown().unwrap().unwrap().success());
    std::fs::remove_dir_all(child.parent().unwrap()).unwrap();
}

fn answer_slowly(id: u64, request: &Request) -> Option<ResponseEnvelope> {
    std::thread::sleep(Duration::from_millis(80));
    answer_well(id, request)
}

#[test]
fn an_absolute_deadline_does_not_restart_between_requests() {
    let (mut backend, peer) = connect(answer_slowly);
    backend.set_deadline(Instant::now() + Duration::from_millis(130));
    backend.set_viewport_size(20, 20).unwrap();
    let failure = backend.snapshot().unwrap_err();
    assert!(
        failure.to_string().contains("exceeded its deadline"),
        "{failure}"
    );
    backend.shutdown().unwrap();
    assert_eq!(
        peer.conversation(),
        ["1 SetViewportSize 20x20", "2 Snapshot"]
    );
}

#[test]
fn abort_is_idempotent_and_preserves_the_reaped_exit_status() {
    let child = write_child_script("abort-child", "#!/bin/sh\nexec sleep 30\n");
    let mut backend = IpcPlayBackend::spawn(&child).unwrap();
    backend.abort().unwrap();
    backend.abort().unwrap();
    assert!(!backend.shutdown().unwrap().unwrap().success());
    std::fs::remove_dir_all(child.parent().unwrap()).unwrap();
}

#[test]
fn cleanup_failure_is_returned_when_an_external_transport_cannot_be_unblocked() {
    struct BlockedAnswer {
        release: std::sync::mpsc::Receiver<()>,
        closed: std::sync::mpsc::Sender<()>,
    }
    impl std::io::Read for BlockedAnswer {
        fn read(&mut self, _buffer: &mut [u8]) -> std::io::Result<usize> {
            self.release.recv().unwrap();
            Ok(0)
        }
    }
    impl Drop for BlockedAnswer {
        fn drop(&mut self) {
            let _ = self.closed.send(());
        }
    }
    let (release, blocked) = std::sync::mpsc::channel();
    let (closed, finished) = std::sync::mpsc::channel();
    let backend = IpcPlayBackend::over_transport(
        BlockedAnswer {
            release: blocked,
            closed,
        },
        std::io::sink(),
        Duration::from_millis(20),
    );
    let failure = backend.snapshot().unwrap_err();
    release.send(()).unwrap();
    finished.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(failure.to_string().contains("cleanup failed"), "{failure}");
    assert!(
        failure
            .to_string()
            .contains("transport worker remained blocked"),
        "{failure}"
    );
    assert!(backend.shutdown().is_err());
}
