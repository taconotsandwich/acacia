//! Command-line dispatch: which arm runs, and what the process exits with.

use std::ffi::OsString;
use std::process::ExitCode;

use crate::entry::execute;
use crate::{run, EMIT_SCRIPT_MANIFESTS};

use super::RecordingBackend;

/// The emit arm writes the document and never reaches the backend: a child
/// asked for manifests must not open a session.
#[test]
fn the_emit_option_emits_and_does_not_serve() {
    let dir = tempfile::tempdir().expect("a scratch directory");
    let path = dir.path().join("scripts.json");
    let mut backend = RecordingBackend::default();

    execute(
        [
            OsString::from(EMIT_SCRIPT_MANIFESTS),
            path.clone().into_os_string(),
        ],
        &mut backend,
    )
    .expect("this image's own manifests must emit");

    assert!(path.is_file(), "no document at {}", path.display());
    assert!(
        backend.calls.is_empty(),
        "the backend was called: {:?}",
        backend.calls
    );
}

#[test]
fn editor_declarations_are_exported_without_starting_play() {
    let dir = tempfile::tempdir().unwrap();
    let artifact = dir.path().join("editor-declarations.json");
    let mut backend = RecordingBackend::default();
    execute(
        [
            OsString::from(crate::EMIT_EDITOR_DECLARATIONS),
            artifact.clone().into_os_string(),
        ],
        &mut backend,
    )
    .unwrap();
    let json = std::fs::read_to_string(artifact).unwrap();
    acacia_script_manifest::editor::parse_declarations(&json).unwrap();
    assert!(backend.calls.is_empty());
}

#[test]
fn a_rejected_command_line_fails_without_touching_the_backend() {
    let mut backend = RecordingBackend::default();

    let message = execute(["--nope"], &mut backend).expect_err("an unknown option must fail");

    assert!(message.contains("--nope"), "{message}");
    assert!(backend.calls.is_empty());
}

/// `run` is the exit-code face of the dispatch: a command line the child
/// refused is a non-zero exit, which is what the spawning host reads.
#[test]
fn a_rejected_command_line_exits_non_zero() {
    let mut backend = RecordingBackend::default();

    let code = run(["--nope"], &mut backend);

    assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::FAILURE));
}

/// So is an emission that could not be written.
#[test]
fn a_failed_emission_exits_non_zero() {
    let dir = tempfile::tempdir().expect("a scratch directory");
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, "").expect("a file where a directory would have to be");
    let mut backend = RecordingBackend::default();

    let code = run(
        [
            OsString::from(EMIT_SCRIPT_MANIFESTS),
            blocker.join("scripts.json").into_os_string(),
        ],
        &mut backend,
    );

    assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::FAILURE));
}

#[test]
fn play_only_backend_refuses_project_tests_without_starting_play() {
    let mut backend = RecordingBackend::default();
    let message = execute([crate::PROJECT_TESTS], &mut backend).unwrap_err();
    assert!(message.contains("project-tests worker"), "{message}");
    assert!(backend.calls.is_empty());
}
