use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(20);

#[track_caller]
pub fn wait_until<T>(
    what: &str,
    patience: Option<Duration>,
    mut condition: impl FnMut() -> Option<T>,
) -> T {
    let deadline = Instant::now() + patience.unwrap_or(PATIENCE);
    loop {
        if let Some(value) = condition() {
            return value;
        }
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub fn run_checked<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> T {
    let (completed, completion) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let result = run();
        let _ = completed.send(result);
    });
    let result = completion
        .recv_timeout(Duration::from_secs(30))
        .expect("media workload did not finish before its hang watchdog");
    worker.join().expect("media workload thread");
    result
}
