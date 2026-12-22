use std::sync::{Arc, atomic::AtomicBool};

use acacia_editor_protocol::jobs::{JobStatus, JobStore};
use acacia_import_cli::ImportCliError;
use serde_json::{Value, json};

use super::*;
use crate::routes::{self, RouteReply};

fn project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = 'imported'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    project
}

fn call(project: &Path, arguments: Value) -> Result<RouteReply, CliError> {
    routes::run(api::PROJECT_IMPORT, Some(project), arguments, Arc::default(), None)
}

fn import_error(error: &CliError) -> &ImportCliError {
    match error {
        CliError::ImportCli(error) => error,
        error => panic!("{error}"),
    }
}

fn failure(project: &Path, arguments: Value) -> CliError {
    call(project, arguments).unwrap().error.expect("the import fails")
}

#[test]
fn an_import_without_assets_fails_whatever_it_imports() {
    let project = project();
    for arguments in [json!({}), json!({"paths":["assets/a.png"]})] {
        let error = failure(project.path(), arguments);
        assert!(
            matches!(import_error(&error), ImportCliError::MissingAssetsDirectory { .. }),
            "{error}"
        );
    }
}

#[test]
fn paths_outside_the_assets_folder_are_refused() {
    let project = project();
    std::fs::create_dir(project.path().join("assets")).unwrap();
    for path in [
        "notes.txt",
        "assets",
        "assets/",
        "assets/../acacia.toml",
        "/assets/a.png",
        "assets//a.png/..",
    ] {
        let error = failure(project.path(), json!({"paths":[path]}));
        assert!(
            matches!(import_error(&error), ImportCliError::AssetPathOutsideAssets { .. }),
            "{path}: {error}"
        );
    }
}

#[test]
fn a_source_takes_no_paths_and_a_force_takes_paths() {
    let project = project();
    for arguments in [
        json!({"source":"model.glb","paths":["assets/a.png"]}),
        json!({"paths":[]}),
        json!({"force":true}),
        json!({"source":"model.glb","force":true}),
    ] {
        let error = failure(project.path(), arguments.clone());
        assert!(matches!(error, CliError::ImportSelection), "{arguments}: {error}");
    }
}

#[test]
fn an_import_that_is_cancelled_before_it_starts_ends_cancelled() {
    let project = project();
    std::fs::create_dir(project.path().join("assets")).unwrap();
    let reply = routes::run(
        api::PROJECT_IMPORT,
        Some(project.path()),
        json!({}),
        Arc::new(AtomicBool::new(true)),
        None,
    )
    .unwrap();
    assert!(matches!(reply.error, Some(CliError::Cancelled)));
    let job = JobStore::read(project.path(), reply.job_id.unwrap().as_str()).unwrap();
    assert_eq!(job.status, JobStatus::Cancelled);
    assert!(job.cancellation_requested);
}

#[test]
fn the_import_route_refuses_what_its_spec_does_not_name() {
    let project = project();
    assert!(call(project.path(), json!({"settings":{}})).is_err());
    assert!(call(project.path(), json!({"paths":"assets/a.png"})).is_err());
    assert!(
        call(
            project.path(),
            json!({"role":"editor","target":"linux","paths":["assets/a.png"]})
        )
        .is_ok()
    );
}
