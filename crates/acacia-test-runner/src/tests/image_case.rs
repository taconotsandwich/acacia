use std::{
    path::Path,
    process::Command,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

use super::*;
use crate::{TestImage, TestTarget, run_image_case};

#[test]
fn an_image_case_requires_a_device_target() {
    let directory = tempfile::tempdir().unwrap();
    let result = run_image_case(
        &TestImage::native(directory.path().join("player")),
        &descriptor(),
        "fixture-device",
        &directory.path().join("artifacts"),
        Arc::new(AtomicBool::new(false)),
    );
    assert_eq!(result.status, TestStatus::Failed);
    assert_eq!(result.failures.len(), 1);
    assert_eq!(result.failures[0].kind, FailureKind::Capability);
}

#[test]
fn an_image_case_that_names_a_plan_is_refused_before_it_takes_a_device() {
    let directory = tempfile::tempdir().unwrap();
    let mut planned = descriptor();
    planned.options.plan = "duel".into();
    planned.options.instance = "client".into();
    let image = TestImage {
        target: TestTarget::Android,
        ..TestImage::native(directory.path().join("app.apk"))
    };
    let artifacts = directory.path().join("artifacts");
    let result = run_image_case(
        &image,
        &planned,
        "fixture-device",
        &artifacts,
        Arc::new(AtomicBool::new(false)),
    );
    assert_eq!(result.status, TestStatus::Failed);
    let [failure] = &*result.failures else {
        panic!("{:?}", result.failures);
    };
    assert_eq!(failure.kind, FailureKind::Capability);
    assert!(
        failure.message.contains("with the target native, not android"),
        "{failure}"
    );
    assert!(!artifacts.exists());
}

#[test]
fn a_failed_device_install_becomes_a_failed_result_that_names_adb() {
    let directory = tempfile::tempdir().unwrap();
    let adb = directory.path().join("adb");
    acacia_process_supervisor::write_executable(&adb, include_str!("../device/fixtures/adb.sh").as_bytes())
        .expect("write the executable");
    let mut paths = vec![directory.path().to_path_buf()];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "tests::image_case::failed_install_child",
            "--ignored",
            "--nocapture",
        ])
        .env("PATH", std::env::join_paths(paths).unwrap())
        .env("DEVICE_FIXTURE", directory.path())
        .env("DEVICE_MODE", "install-failure");
    let output = acacia_process_supervisor::run_captured(
        &mut command,
        "image case child",
        Some(Instant::now() + Duration::from_secs(20)),
        &|| false,
        &[],
    )
    .unwrap();
    assert!(
        output.status.success() && directory.path().join("checked").exists(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[ignore = "private subprocess entry; invoked with a fake adb on PATH"]
fn failed_install_child() {
    let directory = std::env::var_os("DEVICE_FIXTURE").unwrap();
    let directory = Path::new(&directory);
    let image = TestImage {
        target: TestTarget::Android,
        artifact: directory.join("app.apk"),
        executable: None,
        bundle_id: Some("org.acacia.fixture.acaciatests".into()),
    };
    let result = run_image_case(
        &image,
        &descriptor(),
        "fixture-device",
        &directory.join("artifacts"),
        Arc::new(AtomicBool::new(false)),
    );
    assert_eq!(result.descriptor.id, descriptor().id);
    assert_eq!(result.status, TestStatus::Failed);
    assert!(
        result.failures.iter().any(|failure| {
            failure.kind == FailureKind::Infrastructure && failure.message.contains("adb: failed to install")
        }),
        "{:?}",
        result.failures
    );
    std::fs::write(directory.join("checked"), "").unwrap();
}
