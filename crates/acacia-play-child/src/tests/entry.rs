//! Command-line dispatch: which arm runs, and what the process exits with.

use std::ffi::OsString;
#[cfg(feature = "play-backend")]
use std::process::ExitCode;

use crate::EMIT_SCRIPT_MANIFESTS;
use crate::entry::execute;
#[cfg(feature = "play-backend")]
use crate::entry::served_backend;
#[cfg(feature = "play-backend")]
use crate::{PlayImage, run};
#[cfg(feature = "play-backend")]
use acacia_asset::RuntimeRole;

#[cfg(feature = "play-backend")]
use super::RecordingBackend;

/// The emit arm writes the document and never reaches the backend: a child
/// asked for manifests must not open a session.
#[test]
fn the_emit_option_emits_and_does_not_serve() {
    let dir = tempfile::tempdir().expect("a scratch directory");
    let path = dir.path().join("scripts.json");
    execute(
        [OsString::from(EMIT_SCRIPT_MANIFESTS), path.clone().into_os_string()],
        || panic!("metadata must not start Play"),
    )
    .expect("this image's own manifests must emit");

    assert!(path.is_file(), "no document at {}", path.display());
}

#[test]
fn editor_declarations_are_exported_without_starting_play() {
    let dir = tempfile::tempdir().unwrap();
    let artifact = dir.path().join("editor-declarations.json");
    execute(
        [
            OsString::from(crate::EMIT_EDITOR_DECLARATIONS),
            artifact.clone().into_os_string(),
        ],
        || panic!("metadata must not start Play"),
    )
    .unwrap();
    let json = std::fs::read_to_string(artifact).unwrap();
    acacia_script_manifest::editor::parse_declarations(&json).unwrap();
}

#[test]
fn a_rejected_command_line_fails_without_touching_the_backend() {
    let message = execute(["--nope"], || panic!("invalid arguments must not start Play"))
        .expect_err("an unknown option must fail");

    assert!(message.contains("--nope"), "{message}");
}

/// `run` is the exit-code face of the dispatch: a command line the child
/// refused is a non-zero exit, which is what the spawning host reads.
#[test]
#[cfg(feature = "play-backend")]
fn a_rejected_command_line_exits_non_zero() {
    let mut backend = RecordingBackend::default();

    let code = run(["--nope"], &mut backend, RuntimeRole::Client);

    assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::FAILURE));
}

/// So is an emission that could not be written.
#[test]
#[cfg(feature = "play-backend")]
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
        RuntimeRole::Client,
    );

    assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::FAILURE));
}

#[test]
fn play_only_backend_refuses_project_tests_without_starting_play() {
    let message = execute([crate::PROJECT_TESTS], || {
        panic!("project test dispatch must not start Play")
    })
    .unwrap_err();
    assert!(message.contains("project-tests worker"), "{message}");
}

/// The image decides the role: only a server runs `acacia-http-server`, so only
/// a server image has to link it, and each role plays with the packages its
/// image names.
#[test]
#[cfg(feature = "play-backend")]
fn the_backend_plays_the_role_and_packages_of_its_image() {
    use acacia_editor_play::{PlayModeBackend, PlaySessionStart};

    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-http-server\"]\n",
    )
    .unwrap();
    let mut imports = acacia_asset::ProjectImportStore::begin_write(project.path()).unwrap();
    let _ = imports.manifest_mut(&acacia_asset::ImportTarget::editor());
    imports.commit().unwrap();
    let world = acacia_editor_play::backend_contract::minimal_world();

    for (image, role) in [
        (PlayImage::Client(&[]), RuntimeRole::Client),
        (
            PlayImage::Server(&["acacia-core", "acacia-http-server"]),
            RuntimeRole::Server,
        ),
    ] {
        assert_eq!(image.role(), role);
        let mut backend = served_backend(image);
        backend
            .enter(PlaySessionStart::new(&world, project.path()))
            .unwrap_or_else(|error| panic!("{image:?}: {error}"));
        backend.exit().unwrap();
    }
    let error = served_backend(PlayImage::Server(&["acacia-core"]))
        .enter(PlaySessionStart::new(&world, project.path()))
        .expect_err("a server image must link the server's packages")
        .to_string();
    assert!(error.contains("`acacia-http-server`"), "{error}");
}
