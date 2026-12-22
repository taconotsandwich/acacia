use super::*;
use crate::session_thread::SessionThread;
use std::{
    task::Waker,
    time::{Duration, Instant},
};

/// A running session on a project that can import, as a headless host runs one.
struct Project {
    owner: SessionThread,
    temp: tempfile::TempDir,
}

impl Project {
    fn start() -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir(temp.path().join("assets")).unwrap();
        std::fs::write(
            temp.path().join("acacia.toml"),
            "[project]\nname = \"importing\"\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = []\n",
        )
        .unwrap();
        let root = temp.path().to_owned();
        let owner = SessionThread::spawn_services(move || {
            let (session, _) = EditorSession::open_project(&root, None)?;
            EditorServices::headless(session).map_err(Into::into)
        })
        .unwrap();
        owner
            .handle()
            .run_frames(Duration::from_millis(5), Waker::noop().clone());
        Self { owner, temp }
    }

    fn run(&self, arguments: Value) -> Value {
        let response = self
            .owner
            .handle()
            .dispatch(acacia_editor_protocol::agentic::request("run", arguments).unwrap());
        assert!(response.is_success(), "{response:?}");
        let id = serde_json::to_value(response.value).unwrap()["jobId"].clone();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let response = self
                .owner
                .handle()
                .dispatch(acacia_editor_protocol::agentic::request("observe", json!({"jobId":id})).unwrap());
            let job = serde_json::to_value(response.value).unwrap()["job"].clone();
            if !matches!(job["status"].as_str(), Some("queued" | "running")) {
                return job;
            }
            assert!(Instant::now() < deadline, "{job}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn the_step_after_an_import_finds_the_imported_asset() {
    let project = Project::start();
    std::fs::write(project.temp.path().join("assets/hero.txt"), "hero").unwrap();
    let job = project.run(json!({"batch":[
        {"operation":routes::api::ASSETS_EDITOR_ASSETS_IMPORT,"args":{"paths":["assets/hero.txt"]}},
        {"operation":routes::api::ASSETS_EDITOR_ASSETS_GET_ASSET_AT_PATH,"args":{"path":"assets/hero.txt"}}
    ]}));
    assert_eq!(job["status"], "succeeded", "{job}");
    let results = &job["result"]["results"];
    assert_eq!(results[0]["value"]["message"], "Imported hero.txt.", "{job}");
    let id = results[1]["value"]["id"].as_str().unwrap();
    let assets = project
        .owner
        .handle()
        .dispatch(acacia_editor_protocol::agentic::request("observe", json!({"topic":"assets.changed"})).unwrap());
    let assets = serde_json::to_value(assets.value).unwrap();
    let latest = &assets["events"].as_array().unwrap().last().unwrap()["data"];
    assert!(latest["count"].as_u64().unwrap() >= 1, "{assets}");
    assert!(latest["revision"].as_u64().unwrap() >= 1, "{assets}");
    assert_eq!(results[0]["value"]["result"]["assetIds"], json!([id]), "{job}");

    std::fs::write(project.temp.path().join("assets/guest.txt"), "guest").unwrap();
    let job = project.run(json!({
        "operation":routes::api::ASSETS_EDITOR_ASSETS_IMPORT,
        "args":{"paths":["assets/guest.txt","assets/hero.txt"],"force":true}
    }));
    assert_eq!(job["status"], "succeeded", "{job}");
    let imported = &job["result"]["value"];
    assert_eq!(imported["message"], "Imported 2 assets.", "{job}");
    let assets = imported["result"]["assetIds"].as_array().unwrap();
    assert_eq!(assets.len(), 2, "{job}");
    assert_ne!(assets[0], id, "{job}");
    assert_eq!(assets[1], id, "{job}");
    project.owner.stop().unwrap();
}

#[test]
fn an_import_of_a_missing_file_fails_before_it_starts_a_job() {
    let project = Project::start();
    let job = project.run(json!({
        "operation":routes::api::ASSETS_EDITOR_ASSETS_IMPORT,"args":{"paths":["assets/missing.txt"]}
    }));
    assert_eq!(job["status"], "failed", "{job}");
    assert!(
        job["result"]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("assets/missing.txt")
    );
    project.owner.stop().unwrap();
}

#[test]
fn an_import_answers_at_once_with_its_job_and_what_it_imports() {
    let project = Project::start();
    for name in ["hero", "guest"] {
        std::fs::write(project.temp.path().join(format!("assets/{name}.txt")), name).unwrap();
    }
    let import = |paths: &[&str]| {
        let paths = paths.iter().map(|path| (*path).into()).collect();
        project.owner.handle().dispatch(
            EditorHostRequest::new(routes::api::ASSETS_EDITOR_ASSETS_IMPORT)
                .with_argument("paths", EditorHostValue::List(paths)),
        )
    };

    for (paths, message) in [
        (&["assets/hero.txt"][..], "Importing assets/hero.txt."),
        (&["assets/hero.txt", "assets/guest.txt"][..], "Importing 2 assets."),
    ] {
        let response = import(paths);
        assert!(response.is_success(), "{response:?}");
        let started = serde_json::to_value(response.value).unwrap();
        assert!(started["jobId"].is_u64(), "{started}");
        assert_eq!(started["message"], message);
    }

    let nothing = import(&[]).error.unwrap();
    assert_eq!(nothing.kind, EditorHostErrorKind::InvalidArguments);
    assert!(nothing.message.contains("at least one path"), "{}", nothing.message);
    project.owner.stop().unwrap();
}
