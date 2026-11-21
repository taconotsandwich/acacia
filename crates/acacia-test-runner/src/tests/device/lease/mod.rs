use std::{process::Command, time::Duration};

use super::*;

const CHILD_ROOT: &str = "ACACIA_DEVICE_LEASE_TEST_ROOT";
const CHILD_MODE: &str = "ACACIA_DEVICE_LEASE_TEST_MODE";

fn child(root: &Path, mode: &str) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "device::lease::tests::lease_child",
            "--ignored",
            "--nocapture",
        ])
        .env(CHILD_ROOT, root)
        .env(CHILD_MODE, mode);
    let output = acacia_process_supervisor::run_captured(
        &mut command,
        "device lease child",
        Some(Instant::now() + Duration::from_secs(10)),
        &|| false,
    )
    .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn device_lease_bounds_cross_process_contention_and_releases_after_cleanup() {
    let directory = tempfile::tempdir().unwrap();
    let canceled = Arc::new(AtomicBool::new(false));
    let held = acquire_in(
        directory.path(),
        TestTarget::Android,
        "emulator:5554",
        "org.acacia.first.acaciatests",
        &canceled,
        Instant::now() + Duration::from_secs(1),
    )
    .unwrap();
    // A different bundle shares the device lifecycle and port, so must wait.
    child(directory.path(), "deadline");
    child(directory.path(), "cancel");
    let other_device = acquire_in(
        directory.path(),
        TestTarget::Android,
        "emulator:5556",
        "org.acacia.second.acaciatests",
        &canceled,
        Instant::now() + Duration::from_secs(1),
    )
    .unwrap();
    let mut lease = super::super::DeviceLease {
        target: TestTarget::Android,
        device: "emulator:5554".into(),
        bundle: "org.acacia.first.acaciatests".into(),
        forward: None,
        install_requested: false,
        boot_requested: false,
        forward_baseline: None,
        closed: false,
        device_lock: Some(held),
    };
    lease.close().unwrap();
    child(directory.path(), "acquire");
    drop(other_device);
}

#[test]
#[ignore = "private subprocess entry; run by the cross-process lease test"]
fn lease_child() {
    let root = std::env::var_os(CHILD_ROOT).expect("lease parent supplies root");
    let mode = std::env::var(CHILD_MODE).expect("lease parent supplies mode");
    let canceled = Arc::new(AtomicBool::new(false));
    let cancellation = Arc::clone(&canceled);
    let cancel_thread = (mode == "cancel").then(|| {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            cancellation.store(true, Ordering::Release);
        })
    });
    let started = Instant::now();
    let result = acquire_in(
        Path::new(&root),
        TestTarget::Android,
        "emulator:5554",
        "org.acacia.second.acaciatests",
        &canceled,
        started + Duration::from_millis(if mode == "deadline" { 100 } else { 2_000 }),
    );
    if mode == "cancel" {
        acacia_benchmark_support::MeasurementTimer::since(started)
            .finish("device.lease-cancellation");
    }
    if let Some(thread) = cancel_thread {
        thread.join().unwrap();
    }
    match mode.as_str() {
        "deadline" => assert!(result.unwrap_err().contains("deadline")),
        "cancel" => {
            assert!(result.unwrap_err().contains("canceled"));
        }
        "acquire" => drop(result.unwrap()),
        _ => panic!("unknown lease child mode {mode}"),
    }
}
