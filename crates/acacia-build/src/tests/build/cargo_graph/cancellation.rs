use super::*;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::{
    sync::{Arc, atomic::AtomicBool},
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
