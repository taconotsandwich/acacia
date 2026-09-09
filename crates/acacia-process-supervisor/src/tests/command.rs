use std::{
    env,
    io::{self, Write},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use super::run_bounded;
use crate::capture::{
    read_bounded_pipe, MAX_CAPTURE_BYTES_PER_STREAM, MAX_DISPLAY_BYTES_PER_STREAM,
};

const CHILD_MODE: &str = "ACACIA_C11_BOUNDED_CHILD_MODE";
const CHILD_FILTER: &str = "command::tests::c11_bounded_subprocess_child";

#[test]
fn bounded_subprocess_captures_both_streams() {
    let output =
        run_child("success", Duration::from_secs(5)).expect("bounded child should complete");
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("bounded-child-stdout"));
    assert!(String::from_utf8_lossy(&output.stderr).contains("bounded-child-stderr"));
}

#[test]
fn bounded_subprocess_force_kills_and_reaps_timeout() {
    let started = Instant::now();
    let failure =
        run_child("timeout", Duration::from_millis(200)).expect_err("child should time out");
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(failure.contains("timed out after 200 ms"));
    assert!(failure.contains("stdout:"));
    assert!(failure.contains("stderr:"));
}

#[test]
fn bounded_subprocess_contains_a_descendant_that_retains_output_handles() {
    let started = Instant::now();
    let failure = run_child("spawn-descendant", Duration::from_secs(2))
        .expect_err("a surviving descendant must invalidate bounded completion");
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(failure.contains("descendant processes remained"));
    assert!(failure.contains("bounded-child-stdout"));
}

#[test]
fn bounded_subprocess_rejects_floods_on_each_output_stream() {
    for (mode, stream) in [("oversize-stdout", "stdout"), ("oversize-stderr", "stderr")] {
        let started = Instant::now();
        let failure = run_child(mode, Duration::from_secs(5))
            .expect_err("oversized output must invalidate bounded completion");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(failure.contains(&format!(
            "child {stream} exceeded the 8388608-byte capture limit"
        )));
        assert!(
            failure.len() < 2 * MAX_DISPLAY_BYTES_PER_STREAM + 4096,
            "overflow diagnostic must use bounded output previews"
        );
    }
}

#[test]
fn pipe_reader_stores_the_limit_and_consumes_only_one_overflow_byte() {
    let consumed = Arc::new(AtomicUsize::new(0));
    let capture = read_bounded_pipe(CountingFlood {
        remaining: MAX_CAPTURE_BYTES_PER_STREAM + 4096,
        consumed: Arc::clone(&consumed),
    });

    assert!(capture.overflowed);
    assert!(capture.failure.is_none());
    assert_eq!(capture.bytes.len(), MAX_CAPTURE_BYTES_PER_STREAM);
    assert_eq!(
        consumed.load(Ordering::SeqCst),
        MAX_CAPTURE_BYTES_PER_STREAM + 1
    );
}

#[test]
#[ignore = "subprocess helper selected exactly by its contained parent"]
#[expect(
    clippy::zombie_processes,
    reason = "the fixture exits without waiting so process containment must reap its descendant"
)]
fn c11_bounded_subprocess_child() {
    let Some(mode) = env::var_os(CHILD_MODE) else {
        return;
    };
    io::stdout().write_all(b"bounded-child-stdout\n").unwrap();
    io::stdout().flush().unwrap();
    io::stderr().write_all(b"bounded-child-stderr\n").unwrap();
    io::stderr().flush().unwrap();
    if mode == "spawn-descendant" {
        Command::new(env::current_exe().expect("current test executable"))
            .args([
                "--exact",
                CHILD_FILTER,
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_MODE, "timeout")
            .stdin(Stdio::null())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn bounded descendant");
        return;
    }
    if mode == "timeout" {
        thread::sleep(Duration::from_secs(30));
    }
    if mode == "oversize-stdout" {
        io::stdout()
            .write_all(&vec![b'x'; MAX_CAPTURE_BYTES_PER_STREAM])
            .unwrap();
    }
    if mode == "oversize-stderr" {
        io::stderr()
            .write_all(&vec![b'x'; MAX_CAPTURE_BYTES_PER_STREAM])
            .unwrap();
    }
}

struct CountingFlood {
    remaining: usize,
    consumed: Arc<AtomicUsize>,
}

impl io::Read for CountingFlood {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = buffer.len().min(self.remaining);
        buffer[..read].fill(b'x');
        self.remaining -= read;
        self.consumed.fetch_add(read, Ordering::SeqCst);
        Ok(read)
    }
}

fn run_child(mode: &str, timeout: Duration) -> Result<super::CapturedOutput, String> {
    let mut command = Command::new(env::current_exe().expect("current test executable"));
    command
        .args([
            "--exact",
            CHILD_FILTER,
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_MODE, mode);
    run_bounded(&mut command, "bounded child fixture", timeout)
}
