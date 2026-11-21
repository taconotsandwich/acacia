use std::{
    fs::OpenOptions,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use acacia_file_lock::FileLock;

use super::{DotnetSdkError, fixture_resolved, install, seed_complete_install};
use crate::DotnetSdkControl;

#[test]
fn sdk_install_lock_obeys_the_callers_deadline_without_touching_the_cache() {
    let directory = tempfile::tempdir().unwrap();
    let manifest = fixture_resolved();
    let (root, _) = seed_complete_install(directory.path(), &manifest, "10.0.403");
    let _lock = FileLock::lock(
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.parent().unwrap().join("install.lock"))
            .unwrap(),
    )
    .unwrap();
    let start = Instant::now();
    let measurement = acacia_benchmark_support::MeasurementTimer::since(start);
    let error = install::ensure(
        directory.path(),
        manifest,
        &DotnetSdkControl {
            deadline: Some(start + Duration::from_millis(40)),
            cancellation: None,
        },
    )
    .unwrap_err();
    measurement.finish("scripting-build.sdk.install-lock-deadline");
    assert!(
        matches!(error, DotnetSdkError::Process(ref failure)
        if failure.kind == acacia_process_supervisor::ProcessRunErrorKind::Deadline),
        "{error}"
    );
    assert!(root.join(".acacia-dotnet-sdk-complete").is_file());
}

#[test]
fn canceling_a_running_version_probe_preserves_the_sdk_and_cleans_its_child() {
    let directory = tempfile::tempdir().unwrap();
    let manifest = fixture_resolved();
    let (root, _) = seed_complete_install(directory.path(), &manifest, "10.0.403");
    crate::test_executable::write_executable(
        &root.join("dotnet"),
        "#!/bin/sh\nsleep 30 &\nchild=$!\nprintf '%s' \"$child\" > \"$DOTNET_ROOT/child-pid\"\nwait \"$child\"\n",
    );
    let canceled = Arc::new(AtomicBool::new(false));
    let control = DotnetSdkControl {
        deadline: Some(Instant::now() + Duration::from_secs(15)),
        cancellation: Some(Arc::clone(&canceled)),
    };
    let marker = root.join("child-pid");
    let signal = std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(10);
        while !marker.is_file() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        canceled.store(true, Ordering::Release);
        marker.is_file()
    });
    let error = install::ensure(directory.path(), manifest, &control).unwrap_err();
    assert!(
        signal.join().unwrap(),
        "version probe did not start: {error}"
    );
    let DotnetSdkError::Process(error) = error else {
        panic!("{error}")
    };
    assert_eq!(
        error.kind,
        acacia_process_supervisor::ProcessRunErrorKind::Canceled
    );
    assert!(error.cleanup_complete, "{error}");
    assert!(root.join(".acacia-dotnet-sdk-complete").is_file());
    assert!(
        root.join("child-pid").is_file(),
        "cancellation must not reinstall the SDK"
    );
}

#[test]
fn workload_lock_can_be_canceled_before_starting_an_installer() {
    let directory = tempfile::tempdir().unwrap();
    let manifest = fixture_resolved();
    let (root, _) = seed_complete_install(directory.path(), &manifest, "10.0.403");
    let sdk = install::ensure(directory.path(), manifest, &Default::default()).unwrap();
    let _lock = FileLock::lock(
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.parent().unwrap().join("install.lock"))
            .unwrap(),
    )
    .unwrap();
    let error = sdk
        .ensure_wasm_tools(&DotnetSdkControl {
            deadline: None,
            cancellation: Some(Arc::new(AtomicBool::new(true))),
        })
        .unwrap_err();
    assert!(
        matches!(error, DotnetSdkError::Process(ref failure)
        if failure.kind == acacia_process_supervisor::ProcessRunErrorKind::Canceled),
        "{error}"
    );
    assert!(!root.join("workload-invocations").exists());
}
