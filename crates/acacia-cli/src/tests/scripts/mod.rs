use std::sync::{Arc, atomic::AtomicBool};

use acacia_editor_protocol::{
    jobs::{JobStatus, JobStore},
    routes::api,
};
use serde_json::json;

use crate::routes;

fn project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = 'scripted'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    project
}

#[test]
fn a_project_without_scripts_answers_that_there_is_nothing_to_build() {
    let project = project();
    let reply = routes::run(
        api::PROJECT_SCRIPTS_BUILD,
        Some(project.path()),
        json!({}),
        Arc::default(),
        None,
    )
    .unwrap();
    assert!(reply.error.is_none(), "{:?}", reply.error);
    let value = reply.value.unwrap();
    assert!(
        value["message"].as_str().unwrap().contains("nothing to build"),
        "{value}"
    );
    assert_eq!(value["behaviors"], json!([]));
    assert_eq!(value["outputDir"], json!(null));
    let job = JobStore::read(project.path(), reply.job_id.unwrap().as_str()).unwrap();
    assert_eq!(job.status, JobStatus::Succeeded);
}

#[test]
fn a_script_build_that_is_cancelled_before_it_starts_ends_cancelled() {
    let project = project();
    let reply = routes::run(
        api::PROJECT_SCRIPTS_BUILD,
        Some(project.path()),
        json!({}),
        Arc::new(AtomicBool::new(true)),
        None,
    )
    .unwrap();
    assert!(matches!(reply.error, Some(crate::error::CliError::Cancelled)));
    let job = JobStore::read(project.path(), reply.job_id.unwrap().as_str()).unwrap();
    assert_eq!(job.status, JobStatus::Cancelled);
}

#[test]
fn a_script_is_created_without_an_editor_and_an_existing_one_is_refused() {
    let project = project();
    let root = project.path();
    std::fs::write(
        root.join("acacia.toml"),
        "[project]\nname = 'scripted'\n[engine.packages]\nenabled = ['acacia-script-cs']\n",
    )
    .unwrap();
    let create = || {
        let arguments = json!({"name":"PlayerController"});
        routes::run(api::PROJECT_SCRIPTS_CREATE, Some(root), arguments, Arc::default(), None).unwrap()
    };
    let reply = create();
    assert!(reply.error.is_none(), "{:?}", reply.error);
    let created = json!({"path":"assets/scripts/csharp/PlayerController.cs"});
    assert_eq!(reply.value, Some(created.clone()));
    let script = root.join("assets/scripts/csharp/PlayerController.cs");
    assert!(
        std::fs::read_to_string(&script)
            .unwrap()
            .contains("class PlayerController")
    );
    let job = JobStore::read(root, reply.job_id.unwrap().as_str()).unwrap();
    assert_eq!(job.status, JobStatus::Succeeded);
    assert_eq!(job.result, Some(json!({ "value": created })));

    std::fs::write(&script, "edited").unwrap();
    let reply = create();
    assert!(reply.value.is_none());
    let error = reply.error.unwrap().to_string();
    assert!(error.contains("PlayerController.cs"), "{error}");
    assert_eq!(std::fs::read_to_string(&script).unwrap(), "edited");
    let job = JobStore::read(root, reply.job_id.unwrap().as_str()).unwrap();
    assert_eq!(job.status, JobStatus::Failed);
    assert_eq!(job.result, Some(json!({"error":{"code":"failed","message":error}})));
}
