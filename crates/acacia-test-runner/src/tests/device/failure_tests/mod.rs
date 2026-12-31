use std::path::Path;

use super::*;

#[test]
fn interrupted_device_operations_clean_up_effects_before_releasing_the_lease() {
    for mode in [
        "android-install",
        "android-forward",
        "android-permission",
        "android-permission-denied",
        "malformed-forward",
        "ios-boot",
        "ios-install",
        "ios-permission",
        "ios-permission-denied",
        "ios-already-booted",
        "cleanup-failure",
    ] {
        let directory = tempfile::tempdir().unwrap();
        for (name, script) in [
            ("adb", include_str!("../../../device/fixtures/adb.sh")),
            ("xcrun", include_str!("../../../device/fixtures/xcrun.sh")),
        ] {
            let path = directory.path().join(name);
            acacia_process_supervisor::write_executable(&path, script.as_bytes()).expect("write the executable");
        }
        std::fs::write(
            directory.path().join("forwards"),
            "fixture-device tcp:22222 tcp:40123\nother-device tcp:44444 tcp:40123\n",
        )
        .unwrap();
        if mode == "ios-already-booted" {
            std::fs::write(directory.path().join("booted"), "existing").unwrap();
        }
        let mut paths = vec![directory.path().to_path_buf()];
        paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "device::failure_tests::device_operation_child",
                "--ignored",
                "--nocapture",
            ])
            .env("PATH", std::env::join_paths(paths).unwrap())
            .env("DEVICE_FIXTURE", directory.path())
            .env("DEVICE_MODE", mode);
        let output = acacia_process_supervisor::run_captured(
            &mut command,
            mode,
            Some(Instant::now() + Duration::from_secs(20)),
            &|| false,
            &[],
        )
        .unwrap();
        assert!(
            output.status.success(),
            "{mode}: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            directory.path().join("installed").exists(),
            mode == "cleanup-failure",
            "{mode}"
        );
        assert_eq!(
            directory.path().join("booted").exists(),
            mode == "ios-already-booted",
            "{mode}"
        );
        assert_eq!(
            directory.path().join("permission").exists(),
            mode.contains("permission"),
            "{mode}: permission must be explicitly requested"
        );
        assert_eq!(
            std::fs::read_to_string(directory.path().join("forwards")).unwrap(),
            "fixture-device tcp:22222 tcp:40123\nother-device tcp:44444 tcp:40123\n",
            "{mode}"
        );
    }
}

#[test]
#[ignore = "private subprocess entry; invoked by device cleanup failure injection"]
fn device_operation_child() {
    let directory = std::env::var_os("DEVICE_FIXTURE").unwrap();
    let directory = Path::new(&directory);
    let mode = std::env::var("DEVICE_MODE").unwrap();
    let target = if mode.starts_with("ios") {
        TestTarget::IosSimulator
    } else {
        TestTarget::Android
    };
    let canceled = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&canceled);
    let marker = directory.join("trigger");
    let cancel = (mode != "malformed-forward" && !mode.ends_with("denied")).then(|| {
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !marker.exists() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            signal.store(true, Ordering::Release);
        })
    });
    let image = TestImage {
        target,
        artifact: directory.join("app"),
        executable: None,
        bundle_id: Some("org.acacia.fixture.acaciatests".into()),
    };
    let failure = match DeviceLease::launch(
        &image,
        Some("fixture-device"),
        mode.contains("permission"),
        &canceled,
        Instant::now() + Duration::from_secs(10),
    ) {
        Ok(_) => panic!("interrupted launch unexpectedly connected"),
        Err(failure) => failure,
    };
    if let Some(cancel) = cancel {
        cancel.join().unwrap();
    }
    assert!(
        directory.join("trigger").exists(),
        "{mode}: launch never reached injected side effect: {failure}"
    );
    if mode == "malformed-forward" {
        assert!(failure.contains("invalid digit"), "{failure}");
    } else if mode.ends_with("denied") {
        assert!(failure.contains("injected permission denial"), "{failure}");
    } else {
        assert!(failure.contains("canceled"), "{failure}");
    }
    if mode == "cleanup-failure" {
        assert!(
            failure.contains("device cleanup failed") && failure.contains("injected uninstall failure"),
            "{failure}"
        );
    } else {
        assert!(!failure.contains("device cleanup failed"), "{failure}");
    }
    let available = lease::acquire(
        target,
        "fixture-device",
        "org.acacia.next.acaciatests",
        &Arc::new(AtomicBool::new(false)),
        Instant::now() + Duration::from_secs(1),
    )
    .unwrap();
    drop(available);
}
