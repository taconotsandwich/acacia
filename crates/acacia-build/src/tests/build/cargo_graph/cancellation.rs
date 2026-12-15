use super::*;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[test]
fn canceled_dependency_inspection_does_not_start_a_tool() {
    let directory = tempfile::tempdir().unwrap();
    let mut context = build_context(directory.path());
    context.process_cancellation = Some(Arc::new(AtomicBool::new(true)));
    let marker = directory.path().join("metadata-started");
    let failure = run_cargo_metadata(&context, Command::new("touch").arg(&marker), "metadata fixture").unwrap_err();
    let BuildError::Process(failure) = failure else {
        panic!("lost cancellation kind");
    };
    assert_eq!(failure.kind, ProcessRunErrorKind::Canceled);
    assert!(failure.cleanup_complete);
    assert!(!marker.exists());
}

#[test]
fn in_progress_metadata_cancellation_preserves_primary_process_failure() {
    let directory = tempfile::tempdir().unwrap();
    let mut context = build_context(directory.path());
    let canceled = Arc::new(AtomicBool::new(false));
    context.process_cancellation = Some(Arc::clone(&canceled));
    context.process_deadline = Some(Instant::now() + Duration::from_secs(10));
    let marker = directory.path().join("metadata-started");
    let signal = marker.clone();
    let cancel = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !signal.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        canceled.store(true, Ordering::Release);
    });
    let mut command = Command::new("sh");
    command.env("ACACIA_GRAPH_MARKER", &marker).args([
        "-c",
        "printf partial-metadata; touch \"$ACACIA_GRAPH_MARKER\"; sleep 30",
    ]);
    let failure =
        plugin_target_directory_from_command(&context, cargo_path(directory.path()).unwrap(), "fixture", &mut command)
            .unwrap_err();
    cancel.join().unwrap();
    assert!(marker.exists(), "metadata tool never started: {failure}");
    let BuildError::Process(failure) = failure else {
        panic!("metadata parsing replaced process cancellation");
    };
    assert_eq!(failure.kind, ProcessRunErrorKind::Canceled);
    assert!(failure.cleanup_complete);
    assert_eq!(failure.stdout, b"partial-metadata");
}

#[test]
fn dependency_tree_honors_the_build_deadline_before_startup() {
    let directory = tempfile::tempdir().unwrap();
    let mut context = build_context(directory.path());
    context.process_deadline = Some(Instant::now() - Duration::from_millis(1));
    let failure = host_graph_from_cargo_tree(
        &context,
        &cargo_path(directory.path()).unwrap().join("missing.toml"),
        context.rust_target(),
    )
    .unwrap_err();
    let BuildError::Process(failure) = failure else {
        panic!("Cargo ran past the build deadline");
    };
    assert_eq!(failure.kind, ProcessRunErrorKind::Deadline);
    assert!(failure.cleanup_complete);
}

#[test]
fn malformed_metadata_and_failed_tools_keep_their_diagnostics() {
    let directory = tempfile::tempdir().unwrap();
    let context = build_context(directory.path());
    let failure = run_cargo_metadata(
        &context,
        Command::new("sh").args(["-c", "printf invalid-json"]),
        "metadata fixture",
    )
    .unwrap_err();
    assert!(
        matches!(
            failure,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::InvalidCargoMetadataJson { description, .. }
                        if description == "metadata fixture"
                )
        ),
        "unexpected error: {failure:?}"
    );
    let failure = run_cargo_metadata(
        &context,
        Command::new("sh").args(["-c", "printf solver-error >&2; exit 13"]),
        "metadata fixture",
    )
    .unwrap_err();
    assert!(
        matches!(
            failure,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::CargoMetadataNonZeroExit {
                        description,
                        status,
                        stderr,
                    } if description == "metadata fixture"
                        && status.code() == Some(13)
                        && stderr.contains("solver-error")
                )
        ),
        "unexpected error: {failure:?}"
    );
}
