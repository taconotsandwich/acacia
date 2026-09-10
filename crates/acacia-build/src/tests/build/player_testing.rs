use super::*;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::time::Duration;

#[test]
fn concurrent_player_build_waits_for_the_same_cancellable_project_lease() {
    let root = tempfile::tempdir().unwrap();
    let canceled = Arc::new(AtomicBool::new(false));
    let first = lock_build(
        root.path(),
        Instant::now() + Duration::from_secs(5),
        &canceled,
    )
    .unwrap();
    let error = lock_build(
        root.path(),
        Instant::now() + Duration::from_millis(40),
        &canceled,
    )
    .unwrap_err();
    let CliError::Process(error) = error else {
        panic!("expected lock deadline");
    };
    assert_eq!(error.kind, ProcessRunErrorKind::Deadline);
    canceled.store(true, std::sync::atomic::Ordering::Release);
    assert!(matches!(
        lock_build(
            root.path(),
            Instant::now() + Duration::from_secs(5),
            &canceled
        ),
        Err(CliError::Process(_))
    ));
    drop(first);
    canceled.store(false, std::sync::atomic::Ordering::Release);
    lock_build(
        root.path(),
        Instant::now() + Duration::from_secs(5),
        &canceled,
    )
    .unwrap();
}

#[test]
fn an_interrupted_player_build_never_resolves_or_mutates_the_project() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("not-created");
    for (canceled, deadline, expected) in [
        (
            true,
            Instant::now() + Duration::from_secs(1),
            ProcessRunErrorKind::Canceled,
        ),
        (false, Instant::now(), ProcessRunErrorKind::Deadline),
    ] {
        let error = build_packaged_project_tests(
            &project,
            TestPlayerBuildOptions {
                target: TargetPlatform::detect_host(),
                profile: BuildProfile::Dev,
                options: BuildOptions::default(),
            },
            &Arc::new(AtomicBool::new(canceled)),
            deadline,
        )
        .unwrap_err();
        let CliError::Process(error) = error else {
            panic!("expected a process budget error");
        };
        assert_eq!(error.kind, expected);
        assert!(error.cleanup_complete);
        assert!(!project.exists());
    }
}
