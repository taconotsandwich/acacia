use super::*;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

fn project() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("acacia.toml"), "[project]\nname = \"managed-tests\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n").unwrap();
    directory
}

#[test]
fn native_only_test_build_clears_stale_managed_payload_without_a_managed_project() {
    let directory = project();
    let output = directory.path().join("builds/editor/debug/scripts-native");
    std::fs::create_dir_all(&output).unwrap();
    std::fs::write(output.join("Acacia.Testing.dll"), "old test SDK").unwrap();
    std::fs::write(output.join("Game.dll"), "old gameplay assembly").unwrap();
    let built = compile_managed_project_tests(
        directory.path(),
        &Arc::new(AtomicBool::new(false)),
        Instant::now() + Duration::from_secs(30),
    )
    .unwrap();
    assert_eq!(built, dunce::canonicalize(&output).unwrap());
    assert_eq!(std::fs::read_dir(output).unwrap().count(), 0);
    assert!(!directory.path().join("Directory.Build.props").exists());
}

#[test]
fn cancellation_preserves_the_previous_managed_payload_before_setup() {
    for (canceled, deadline, expected) in [
        (
            true,
            Instant::now() + Duration::from_secs(30),
            ProcessRunErrorKind::Canceled,
        ),
        (
            false,
            Instant::now() - Duration::from_millis(1),
            ProcessRunErrorKind::Deadline,
        ),
    ] {
        let directory = project();
        let output = directory.path().join("builds/editor/debug/scripts-native");
        std::fs::create_dir_all(&output).unwrap();
        let previous = output.join("Game.dll");
        std::fs::write(&previous, "previous complete assembly").unwrap();
        let failure = compile_managed_project_tests(
            directory.path(),
            &Arc::new(AtomicBool::new(canceled)),
            deadline,
        )
        .unwrap_err();
        let CliError::Process(failure) = failure else {
            panic!("lost build cancellation kind");
        };
        assert_eq!(failure.kind, expected);
        assert!(failure.cleanup_complete);
        assert_eq!(
            std::fs::read_to_string(previous).unwrap(),
            "previous complete assembly"
        );
    }
}
