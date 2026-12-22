use super::*;
use crate::{file_selection::FileSelection, session_thread::SessionThread};
use acacia_editor::session::EditorCommandStatus;
use std::{
    task::Waker,
    time::{Duration, Instant},
};

fn create_project(root: &std::path::Path) {
    std::fs::create_dir(root.join("assets")).unwrap();
    std::fs::write(
        root.join("acacia.toml"),
        "[project]\nname = \"importing\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = []\n",
    )
    .unwrap();
}

/// A running session on a project that can import, as a headless host runs one.
struct Project {
    owner: SessionThread,
    temp: tempfile::TempDir,
}

impl Project {
    fn start() -> Self {
        Self::start_with(&[])
    }

    /// A project whose `sources` were imported before anything watched it, so
    /// the watcher has none of them to import.
    fn start_with(sources: &[&str]) -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        create_project(temp.path());
        for source in sources {
            std::fs::write(temp.path().join(source), "first").unwrap();
        }
        let root = temp.path().to_owned();
        let sources: Vec<String> = sources.iter().map(|&source| source.into()).collect();
        let owner = SessionThread::spawn_services(move || {
            let (mut session, _) = EditorSession::open_project(&root, None)?;
            if !sources.is_empty() {
                let imported = session.import_assets(&sources, false).0;
                assert!(imported.is_success(), "{imported:?}");
            }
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
            let job = self.observe(json!({"jobId":id}))["job"].clone();
            if !matches!(job["status"].as_str(), Some("queued" | "running")) {
                return job;
            }
            assert!(Instant::now() < deadline, "{job}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn observe(&self, arguments: Value) -> Value {
        let response = self
            .owner
            .handle()
            .dispatch(acacia_editor_protocol::agentic::request("observe", arguments).unwrap());
        serde_json::to_value(response.value).unwrap()
    }

    /// Wait for a run job named `label` to end, whoever started it.
    fn ended(&self, label: &str) -> Value {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let ended = self.observe(json!({"topic":"job.completed"}));
            let jobs = ended["events"].as_array().unwrap().iter();
            let mut jobs = jobs.map(|event| self.observe(json!({"jobId":event["data"]["jobId"]}))["job"].clone());
            if let Some(job) = jobs.find(|job| job["label"] == label) {
                return job;
            }
            assert!(Instant::now() < deadline, "no {label} in {ended}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn with_services<T: Send + 'static>(&self, job: impl FnOnce(&Rc<EditorServices>) -> T + Send + 'static) -> T {
        self.owner.handle().with_services(job).unwrap()
    }
}

#[test]
fn the_step_after_an_import_finds_the_imported_asset() {
    let project = Project::start();
    std::fs::write(project.temp.path().join("assets/hero.txt"), "hero").unwrap();
    let job = project.run(json!({"batch":[
        {"operation":routes::api::PROJECT_IMPORT,"args":{"paths":["assets/hero.txt"]}},
        {"operation":routes::api::EDITOR_SESSION_ASSETS_GET_ASSET_AT_PATH,"args":{"path":"assets/hero.txt"}}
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
        "operation":routes::api::PROJECT_IMPORT,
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
        "operation":routes::api::PROJECT_IMPORT,"args":{"paths":["assets/missing.txt"]}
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
            EditorHostRequest::new(routes::api::PROJECT_IMPORT).with_argument("paths", EditorHostValue::List(paths)),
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

#[test]
fn an_import_no_run_started_is_a_run_job_that_names_the_assets() {
    let project = Project::start();
    std::fs::write(project.temp.path().join("assets/hero.txt"), "hero").unwrap();
    let response = project.owner.handle().dispatch(
        EditorHostRequest::new(routes::api::PROJECT_IMPORT)
            .with_argument("paths", EditorHostValue::List(vec!["assets/hero.txt".into()])),
    );
    let started = serde_json::to_value(response.value).unwrap();
    let job = project.ended("Import hero.txt");
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["message"], "Imported hero.txt.");
    assert_eq!(job["progressPercent"], 100);
    assert_eq!(job["result"]["value"]["jobId"], started["jobId"]);
    let assets = project.owner.handle().read().snapshot.assets.clone();
    let hero = assets.iter().find(|asset| asset.path == "assets/hero.txt").unwrap();
    assert_eq!(job["result"]["value"]["result"]["assetIds"], json!([hero.id]), "{job}");
    project.owner.stop().unwrap();
}

#[test]
fn a_file_picked_to_import_is_imported_by_a_run_job() {
    let project = Project::start();
    let picked = project.temp.path().join("assets/picked.txt");
    std::fs::write(&picked, "picked").unwrap();
    let started = project.with_services(move |services| {
        let selection = FileSelection::import(&services.session().borrow()).unwrap();
        selection.finish(services, &picked)
    });
    assert_eq!(started.status, EditorCommandStatus::Succeeded);
    assert_eq!(started.message, "Importing assets/picked.txt.");
    let job = project.ended("Import picked.txt");
    assert_eq!(job["status"], "succeeded", "{job}");

    let missing = project.temp.path().join("assets/missing.txt");
    let refused = project.with_services(move |services| {
        let selection = FileSelection::import(&services.session().borrow()).unwrap();
        selection.finish(services, &missing)
    });
    assert_eq!(refused.status, EditorCommandStatus::Failed);
    assert!(refused.message.contains("assets/missing.txt"), "{}", refused.message);
    project.owner.stop().unwrap();
}

#[test]
fn stale_assets_are_reimported_by_one_run_job() {
    let project = Project::start_with(&["assets/current.txt", "assets/stale.txt"]);
    let changed = project.temp.path().join("assets/stale.txt");
    let start = project.with_services(move |services| {
        // Written on the session thread, so the watcher cannot see it first.
        std::fs::write(&changed, "second").unwrap();
        let start = services.start_stale_asset_import();
        (start.result, start.job_id)
    });
    assert_eq!(start.0.status, EditorCommandStatus::Succeeded);
    assert_eq!(start.0.message, "Importing assets/stale.txt.");
    assert!(start.1.is_some());
    let job = project.ended("Import stale.txt");
    assert_eq!(job["status"], "succeeded", "{job}");

    let start = project.with_services(|services| {
        let start = services.start_stale_asset_import();
        (start.result, start.job_id)
    });
    assert_eq!(start.0.status, EditorCommandStatus::NoOp);
    assert_eq!(start.0.message, "No stale assets to reimport.");
    assert!(start.1.is_none());
    project.owner.stop().unwrap();
}

#[test]
fn a_session_that_watches_no_files_imports_at_once_and_starts_no_job() {
    let temp = tempfile::tempdir().unwrap();
    create_project(temp.path());
    let services = fixture_with(EditorState::default());
    services.session().borrow_mut().replace_project(temp.path()).unwrap();

    std::fs::write(temp.path().join("assets/hero.txt"), "first").unwrap();
    let start = services.start_asset_import(&["assets/hero.txt".into()], false);
    assert!(start.result.is_success(), "{:?}", start.result);
    assert!(start.job_id.is_none());
    let imported = |services: &EditorServices| {
        let session = services.session().borrow();
        let hero = session.assets().iter().find(|asset| asset.path == "assets/hero.txt");
        hero.cloned().unwrap()
    };
    let first = imported(&services);

    std::fs::write(temp.path().join("assets/hero.txt"), "second").unwrap();
    let start = services.start_stale_asset_import();
    assert!(start.result.is_success(), "{:?}", start.result);
    assert!(start.job_id.is_none());
    let second = imported(&services);
    assert_eq!(second.id, first.id);
    assert!(services.session().borrow().jobs().is_empty());
    assert_eq!(
        services.start_stale_asset_import().result.message,
        "No stale assets to reimport."
    );
    services.shutdown_with_host();
}
