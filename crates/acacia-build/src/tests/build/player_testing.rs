use super::*;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::time::Duration;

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
        let BuildError::Process(error) = error else {
            panic!("expected a process budget error");
        };
        assert_eq!(error.kind, expected);
        assert!(error.cleanup_complete);
        assert!(!project.exists());
    }
}
