//! The Rust half of a script build, up to where a compiler would start.

use super::*;
use std::path::Path;

/// A plugin whose crate is gone, so its build fails before a compiler starts.
const LOST_PLUGIN: &str = "[native_plugins]\ngame = { path = \"missing\", importers = false }\n";

/// Build the edited Rust scripts of `role` in the project with `tables`.
fn build(
    tables: &str,
    role: RuntimeRole,
    cancel: &BuildCancelHandle,
) -> (tempfile::TempDir, Result<BuildOutcome, EditorProjectError>) {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        format!(
            "[project]\nname = \"rust\"\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = [\"acacia-script-rs\"]\n{tables}"
        ),
    )
    .unwrap();
    let params = BuildScriptsParams {
        project_dir: project.path().to_owned(),
        role,
    };
    let built = CommandScriptBuilder.run(&params, cancel, true, &mut |stage| {
        panic!("a project with no C# scripts began '{stage}'")
    });
    (project, built)
}

#[test]
fn a_failed_build_of_rust_scripts_names_the_server_it_was_for() {
    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        let (_project, built) = build(LOST_PLUGIN, role, &BuildCancelHandle::new());
        let failure = match (role, built.unwrap_err()) {
            (RuntimeRole::Server, EditorProjectError::ServerBuildFailed(failure)) => *failure,
            (_, failure) => failure,
        };
        assert!(
            matches!(failure, EditorProjectError::RustScriptBuildFailed(_)),
            "{role:?}: {failure}"
        );
    }
}

#[test]
fn a_cancelled_build_of_rust_scripts_ends_cancelled_for_either_role() {
    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        let cancel = BuildCancelHandle::new();
        cancel.cancel();
        let (_project, built) = build(LOST_PLUGIN, role, &cancel);
        assert!(
            matches!(built, Err(EditorProjectError::BuildCancelled)),
            "{role:?}: {built:?}"
        );
    }
}

#[test]
fn a_client_with_rust_scripts_alone_ends_with_their_image() {
    let (project, built) = build("", RuntimeRole::Client, &BuildCancelHandle::new());
    let built = built.unwrap();
    assert_eq!(built.info_message, "Rust scripts built.");
    assert_eq!(built.output_dir, image_of(project.path(), RuntimeRole::Client));
    assert_ne!(built.output_dir, image_of(project.path(), RuntimeRole::Server));
    assert_eq!(built.script_assembly_path, None);
    let metadata = built.editor_metadata.expect("the editor shows a client's scripts");
    assert!(metadata.behaviors.is_empty());
}

fn image_of(project: &Path, role: RuntimeRole) -> std::path::PathBuf {
    acacia_project::native_plugins::play_image::role_image_root(project, role)
}
