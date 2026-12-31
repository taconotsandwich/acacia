//! The server of a server run, which a script stands in for: a game of the run,
//! as those of a plan are.

use super::*;

#[test]
fn a_cancelled_server_run_asks_its_server_to_stop() {
    let _guard = lock_script_spawn_test();
    let temp = tempfile::tempdir().unwrap();
    let server = write_unix_script(
        temp.path(),
        "server",
        "trap 'touch stopped; exit 0' TERM\ntouch started\nwhile :; do sleep 0.02; done",
    );
    let cancellation = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let run = scope.spawn(|| run_server_executable(&server, None, &cancellation));
        wait_until(|| temp.path().join("started").exists());
        cancellation.store(true, Ordering::Release);
        assert!(matches!(run.join().unwrap(), Err(RunError::Interrupted)));
    });
    assert!(temp.path().join("stopped").exists(), "the server was not asked to stop");
}
