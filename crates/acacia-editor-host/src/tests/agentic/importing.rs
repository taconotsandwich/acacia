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
            let (session, _) = EditorSession::open_project(&root).map_err(|e| e.to_string())?;
            EditorServices::headless(session)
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
            .dispatch(acacia_editor_protocol::agentic::request("agentic.run", arguments).unwrap());
        assert!(response.is_success(), "{response:?}");
        let id = serde_json::to_value(response.value).unwrap()["jobId"].clone();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let response = self.owner.handle().dispatch(
                acacia_editor_protocol::agentic::request("agentic.observe", json!({"jobId":id}))
                    .unwrap(),
            );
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
        {"operation":routes::api::ASSETS_EDITOR_ASSETS_IMPORT,"args":{"path":"assets/hero.txt"}},
        {"operation":routes::api::ASSETS_EDITOR_ASSETS_GET_ASSET_AT_PATH,"args":{"path":"assets/hero.txt"}}
    ]}));
    assert_eq!(job["status"], "succeeded", "{job}");
    let results = &job["result"]["results"];
    assert_eq!(
        results[0]["value"]["message"], "Imported hero.txt.",
        "{job}"
    );
    let id = results[1]["value"]["id"].as_str().unwrap();
    let assets = project.owner.handle().dispatch(
        acacia_editor_protocol::agentic::request(
            "agentic.observe",
            json!({"topic":"assets.changed"}),
        )
        .unwrap(),
    );
    let assets = serde_json::to_value(assets.value).unwrap();
    let latest = &assets["events"].as_array().unwrap().last().unwrap()["data"];
    assert!(latest["count"].as_u64().unwrap() >= 1, "{assets}");
    assert!(latest["revision"].as_u64().unwrap() >= 1, "{assets}");
    assert_eq!(results[0]["value"]["result"]["assetId"], id, "{job}");

    let job = project.run(json!({
        "operation":routes::api::ASSETS_EDITOR_ASSETS_REIMPORT,"args":{"id":id}
    }));
    assert_eq!(job["status"], "succeeded", "{job}");
    project.owner.stop().unwrap();
}

#[test]
fn an_import_of_a_missing_file_fails_before_it_starts_a_job() {
    let project = Project::start();
    let job = project.run(json!({
        "operation":routes::api::ASSETS_EDITOR_ASSETS_IMPORT,"args":{"path":"assets/missing.txt"}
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
