use super::*;
use crate::test_support::world_view::TestWorldView;
use acacia_editor::test_play_backend::Backend;

fn services() -> EditorServices {
    let (_, logs) = acacia_console::LogCollector::channel();
    EditorServices::new(EditorServiceInputs {
        session: Rc::new(RefCell::new(acacia_editor::test_play_backend::session(
            Backend::default(),
        ))),
        managed_editor: Rc::default(),
        dock: DockState::new(),
        world_views: Some(crate::world_view::WorldViews {
            viewport: Box::new(TestWorldView::new(1, 1)),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
            thumbnails: Box::new(TestWorldView::new(1, 1)),
        }),
        logs,
    })
    .unwrap()
}

#[test]
fn shutdown_stops_play_and_rejects_work_while_session_handles_survive() {
    let services = services();
    let session = Rc::clone(services.session());
    session.borrow_mut().install_play_backend(Backend::default()).unwrap();
    session.borrow_mut().enter_play_mode().unwrap();
    assert!(session.borrow().play_backend_active());
    services.shutdown();
    services.shutdown();
    assert!(!session.borrow().play_backend_active());
    assert!(session.borrow().play_session_state().can_enter());
    let build = services
        .background()
        .start_script_build(&mut session.borrow_mut(), true);
    assert!(!build.worker_started);
    assert!(!build.result.is_success());
    drop(services);
    assert!(session.borrow().has_world());
}

#[test]
fn dropping_services_stops_an_active_session_without_explicit_shutdown() {
    let services = services();
    let session = Rc::clone(services.session());
    session.borrow_mut().install_play_backend(Backend::default()).unwrap();
    session.borrow_mut().enter_play_mode().unwrap();
    drop(services);
    assert!(!session.borrow().play_backend_active());
    assert!(session.borrow().play_session_state().can_enter());
}

#[test]
fn play_sees_its_window_focused_while_the_game_view_holds_input() {
    use crate::input_focus::InputContext;
    use acacia_editor::dock::controller::DockWindow;
    let services = services();
    let session = Rc::clone(services.session());
    assert!(
        !session.borrow().play_viewport().focused,
        "nothing holds input before the Game View is clicked"
    );
    let backend = Backend::default();
    let viewports = std::sync::Arc::clone(&backend.viewports);
    session.borrow_mut().install_play_backend(backend).unwrap();
    session.borrow_mut().enter_play_mode().unwrap();
    let focused = || viewports.lock().unwrap().last().map(|sent| sent.focused);

    let claim = services.claim_input(DockWindow::Main, InputContext::Game);
    assert_eq!(focused(), Some(true));
    services.release_input(&DockWindow::Main, &claim);
    assert_eq!(focused(), Some(false));
    services.claim_input(DockWindow::Main, InputContext::Game);
    services.claim_input(DockWindow::Main, InputContext::Viewport);
    assert_eq!(focused(), Some(false), "the Scene view took input from it");
    services.shutdown();
}

#[test]
fn console_and_profiler_actions_publish_results_into_the_shared_session() {
    let services = services();
    let before = services.session().borrow().snapshot().console_entries.len();
    services.submit_console_command("  ");
    assert_eq!(services.session().borrow().snapshot().console_entries.len(), before);
    services.submit_console_command("  command-that-does-not-exist  ");
    let snapshot = services.session().borrow().snapshot();
    assert!(
        snapshot
            .console_entries
            .iter()
            .any(|entry| entry.message == "> command-that-does-not-exist")
    );
    services.select_profiler_frame(u64::MAX - 1);
    assert_eq!(
        services.session().borrow().presentation().profiler.selected,
        Some(u64::MAX - 1)
    );
    assert!(!services.session().borrow().presentation().profiler.follow_live);
    services.follow_live_profiler(true);
    services.set_profiling_enabled(false);
    let profiler = services.session().borrow().presentation().profiler.clone();
    assert!(profiler.follow_live && !services.render().profiling_enabled());
    let directory = tempfile::tempdir().unwrap();
    services.export_trace(
        services.prepare_trace_export(),
        &directory.path().join("missing/profile.json"),
    );
    assert!(
        services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("Failed to write trace"))
    );
    services.export_trace(services.prepare_trace_export(), &directory.path().join("profile.json"));
    let json = std::fs::read_to_string(directory.path().join("profile.json")).unwrap();
    serde_json::from_str::<serde_json::Value>(&json).unwrap();
    services.shutdown();
}

#[test]
fn live_dispatch_validates_and_returns_refresh_and_dock_effects_without_a_frontend() {
    use crate::live_routes::dispatch_line;
    use crate::render_coordinator::tick::EditorSurfaceMetrics;
    let services = services();
    let host = acacia_editor::host::EditorHost::new();
    let metrics = EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    };
    let invalid = dispatch_line(&host, &services, metrics, "not json");
    let response: acacia_editor_protocol::EditorHostResponse = serde_json::from_str(&invalid.line.json).unwrap();
    assert!(!response.is_success());
    services.session().borrow_mut().activate_tool("move");
    let request =
        acacia_editor_protocol::EditorHostRequest::new(acacia_editor_protocol::routes::api::EDITOR_SESSION_UNDO_UNDO);
    let outcome = dispatch_line(&host, &services, metrics, &serde_json::to_string(&request).unwrap());
    assert!(
        outcome
            .line
            .hints
            .contains(&acacia_editor::session::EditorRefreshHint::World)
    );
    assert_eq!(services.session().borrow().snapshot().active_tool.as_str(), "select");
    assert!(!outcome.dock_changed);
    let request = acacia_editor_protocol::EditorHostRequest::new(
        acacia_editor_protocol::routes::api::EDITOR_WINDOW_DOCK_SELECT_PANEL,
    )
    .with_argument(
        "panel",
        acacia_editor_protocol::EditorHostValue::String(acacia_editor::panels::PROFILER.to_owned()),
    );
    let outcome = dispatch_line(&host, &services, metrics, &serde_json::to_string(&request).unwrap());
    let response: acacia_editor_protocol::EditorHostResponse = serde_json::from_str(&outcome.line.json).unwrap();
    assert!(response.is_success());
    assert!(outcome.dock_changed);
    assert!(
        services
            .dock()
            .borrow()
            .is_panel_visible(acacia_editor::panels::PROFILER)
    );
    services.shutdown();
}

/// A platform builder that records what it was asked to build and fails it,
/// as the CLI does for a project without a manifest.
struct FailingPlayerBuilder {
    built: std::sync::Arc<std::sync::Mutex<Vec<acacia_editor::project::PlatformBuildParams>>>,
}

impl crate::builds::PlatformBuilder for FailingPlayerBuilder {
    fn prepare(
        &self,
        project: &str,
        target: &str,
        profile: &str,
        run: bool,
    ) -> Result<acacia_editor::project::PlatformBuildParams, acacia_editor::project::PlatformBuildError> {
        Ok(acacia_editor::project::PlatformBuildParams {
            project_dir: project.into(),
            acacia_bin: "unused-fixture-cli".into(),
            options: acacia_editor::project::PlayerBuildOptions {
                target: Some(target.into()),
                profile: profile.into(),
                ..Default::default()
            },
            run,
        })
    }

    fn run(
        &self,
        params: &acacia_editor::project::PlatformBuildParams,
        _: &acacia_editor::project::BuildCancelHandle,
        _: &mut dyn FnMut(String),
    ) -> Result<acacia_editor::project::PlatformBuildSummary, acacia_editor::project::PlatformBuildError> {
        self.built.lock().unwrap().push(params.clone());
        Err(acacia_editor::project::PlatformBuildError::NonZeroExit { code: Some(1) })
    }
}

/// The session job of the only build, whose run job `started` names.
fn started_build(
    services: &EditorServices,
    started: &acacia_editor_protocol::EditorHostResponse,
) -> acacia_editor::session::EditorJobId {
    let value = serde_json::to_value(&started.value).unwrap();
    let session = services.session().borrow();
    let jobs = session.jobs();
    let ([run], [job]) = (session.run_jobs(), jobs.as_slice()) else {
        panic!("one build is one job: {started:?}");
    };
    assert_eq!(value["jobId"], run.id);
    assert_eq!(run.label, job.label);
    job.id
}

#[test]
fn build_player_route_starts_a_job_with_processors_around_it() {
    crate::initialize_editor_registry();
    use crate::test_support::editor_events::Recorder;
    use acacia_editor::session::EditorJobStatus;
    use acacia_editor_protocol::{EditorHostRequest, routes::api};

    let heard = |code: &Recorder| -> Vec<serde_json::Value> {
        code.take()
            .iter()
            .map(|json| serde_json::from_str(json).unwrap())
            .collect()
    };
    let names = |heard: &[serde_json::Value]| -> Vec<String> {
        heard
            .iter()
            .map(|json| json.get("kind").unwrap_or(&json["stage"]).as_str().unwrap().to_owned())
            .collect()
    };
    // The project enables no platform-build package: the agent's direct build
    // needs none.
    let project = tempfile::tempdir().unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Build", project.path().display().to_string(), "Loaded");
    let services = crate::editor_services::fixture::services_for_session(EditorSession::from_state(state));
    let built = std::sync::Arc::default();
    services
        .background
        .set_platform_builder(std::sync::Arc::new(FailingPlayerBuilder {
            built: std::sync::Arc::clone(&built),
        }));
    let code = Recorder::new(services.session());
    services
        .editor_events
        .connect(code.clone(), &services.session().borrow());
    let host = acacia_editor::host::EditorHost::new();
    let metrics = crate::render_coordinator::tick::EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    };
    let request = EditorHostRequest::new(api::PROJECT_BUILD).with_argument("target", "web".into());
    let refusal = "Build preprocessor Studio.Sign failed: no key";
    code.fail_builds(&[refusal]);

    let refused = services.dispatch(&host, metrics, &request);
    services.deliver_editor_events();

    assert!(!refused.is_success());
    assert_eq!(refused.error.as_ref().unwrap().message, refusal);
    let refused = heard(&code);
    assert_eq!(
        names(&refused),
        ["preprocess"],
        "a refused build has only preprocessing"
    );
    assert_eq!(refused[0]["jobs"], 0, "callbacks can borrow the session");
    assert!(built.lock().unwrap().is_empty());

    code.fail_builds(&[]);
    let request = request
        .with_argument("outputPath", "artifacts/player".into())
        .with_argument("startupNodeAsset", "assets/start.acacia".into())
        .with_argument("aot", true.into())
        .with_argument("role", "server".into());
    let started = services.dispatch(&host, metrics, &request);
    services.deliver_editor_events();

    assert!(started.is_success(), "{started:?}");
    let job = started_build(&services, &started);
    let before = heard(&code);
    assert_eq!(names(&before), ["preprocess", "buildStarted"]);
    assert_eq!(before[0]["build"]["outputPath"], "artifacts/player");
    assert_eq!(before[0]["build"]["startupNodeAsset"], "assets/start.acacia");
    assert_eq!(before[0]["build"]["aot"], true);

    // What the frame loop does once the job ends.
    let report = services.background.wait_player_build(services.session(), job).unwrap();
    services.postprocess_player_build(report);
    services.deliver_editor_events();

    let after = heard(&code);
    assert_eq!(names(&after), ["postprocess", "buildFinished"]);
    assert_eq!(after[0]["result"], "failed");
    assert_eq!(
        after[0]["jobs"], 1,
        "postprocessors can borrow the session, which holds the build's job"
    );
    assert_eq!(after[0]["build"], before[0]["build"]);
    assert!(!after[0]["errors"].as_array().unwrap().is_empty());
    let built = built.lock().unwrap();
    assert_eq!(built.len(), 1);
    let options = &built[0].options;
    assert_eq!(
        options.output_path.as_deref(),
        Some(std::path::Path::new("artifacts/player"))
    );
    assert_eq!(options.startup_node_asset.as_deref(), Some("assets/start.acacia"));
    assert_eq!(options.aot, Some(true));
    assert_eq!(
        options.role,
        acacia_asset::RuntimeRole::Server,
        "a server role request builds the server player"
    );
    let ended = services.session().borrow().job(job).expect("the job");
    assert_eq!(ended.status, EditorJobStatus::Failed);
    assert_eq!(
        ended.message,
        acacia_editor::project::PlatformBuildError::NonZeroExit { code: Some(1) }.to_string(),
        "whoever follows the job learns why it failed"
    );
    services.shutdown_with_host();
}

#[test]
fn build_player_pipeline_async_enforces_package_and_starts_a_job() {
    crate::initialize_editor_registry();
    use acacia_editor::session::EditorJobStatus;
    use acacia_editor_protocol::{EditorHostRequest, EditorHostValue, routes::api};
    use std::collections::BTreeMap;

    let project = tempfile::tempdir().unwrap();
    let manifest = project.path().join("acacia.toml");
    std::fs::write(
        &manifest,
        "[project]\nname = \"build\"\nversion = \"0.1.0\"\n\
         [engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Build", project.path().display().to_string(), "Loaded");
    let services = crate::editor_services::fixture::services_for_session(EditorSession::from_state(state));
    services
        .background
        .set_platform_builder(std::sync::Arc::new(FailingPlayerBuilder {
            built: std::sync::Arc::default(),
        }));
    let host = acacia_editor::host::EditorHost::new();
    let metrics = crate::render_coordinator::tick::EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    };
    let options = EditorHostValue::Object(BTreeMap::from([(
        "waitForCompletion".to_owned(),
        EditorHostValue::Bool(false),
    )]));
    let request = EditorHostRequest::new(api::PROJECT_BUILD)
        .with_argument("id", "linux-dev".into())
        .with_argument("options", options);

    let refused = services.dispatch(&host, metrics, &request);
    assert!(!refused.is_success(), "{refused:?}");
    assert!(refused.error.unwrap().message.contains("acacia-platform-build"));
    assert!(
        services
            .session()
            .borrow()
            .presentation()
            .build
            .error
            .contains("acacia-platform-build")
    );

    std::fs::write(
        &manifest,
        "[project]\nname = \"build\"\nversion = \"0.1.0\"\n\
         [engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-platform-build\", \"acacia-platform-linux\"]\n",
    )
    .unwrap();
    let started = services.dispatch(&host, metrics, &request);
    assert!(started.is_success(), "{started:?}");
    let job = started_build(&services, &started);
    let busy = services.dispatch(&host, metrics, &request);
    assert!(!busy.is_success(), "{busy:?}");
    assert!(busy.error.unwrap().message.contains("already running"));

    let _ = services.background.wait_player_build(services.session(), job).unwrap();
    let ended = services.session().borrow().job(job).expect("the job");
    assert_eq!(ended.status, EditorJobStatus::Failed);
    services.shutdown_with_host();
}

#[test]
fn headless_services_capture_tracing_warnings_for_console_queries() {
    use acacia_editor_protocol::{EditorHostRequest, routes::api};
    use tracing_subscriber::layer::SubscriberExt;

    let subscriber = tracing_subscriber::registry().with(crate::logs::console_tracing_layer());
    tracing::subscriber::with_default(subscriber, || {
        let services = Rc::new(EditorServices::headless(EditorSession::new()).unwrap());
        services.deliver_editor_events();
        let host = acacia_editor::host::EditorHost::new();
        let metrics = crate::render_coordinator::tick::EditorSurfaceMetrics {
            world: None,
            asset_preview: None,
            game_view: None,
        };
        tracing::warn!(
            target: "acacia::test_headless_console",
            "headless tracing warning reaches console"
        );
        let request = EditorHostRequest::new(api::EDITOR_SESSION_CONSOLE_GET_ENTRIES);
        let response = services.dispatch(&host, metrics, &request);
        assert!(response.is_success(), "{response:?}");
        let entries = serde_json::to_value(&response.value).unwrap();
        let entries = entries.as_array().expect("console entry array");
        assert!(
            entries.iter().any(|entry| {
                entry["level"] == "Warn"
                    && entry["source"] == "acacia::test_headless_console"
                    && entry["message"] == "headless tracing warning reaches console"
            }),
            "tracing warning missing from console entries: {entries:?}"
        );
        services.deliver_editor_events();
        let page = services
            .agentic_board
            .events()
            .observe(acacia_editor_protocol::agentic::ObserveArguments {
                topic: Some("console.changed".into()),
                limit: Some(16),
                ..Default::default()
            })
            .unwrap();
        let events = page["events"].as_array().expect("console.changed events");
        assert!(
            events.iter().any(|event| event["topic"] == "console.changed"),
            "console.changed event missing: {page}"
        );
        services.shutdown();
    });
}

#[test]
fn read_play_input_registers_pumps_forwarded_to_the_session() {
    struct CountingPump(std::rc::Rc<std::cell::Cell<usize>>);
    impl crate::play_input::PlayInputPump for CountingPump {
        fn forward(&mut self, _session: &mut EditorSession) {
            self.0.set(self.0.get() + 1);
        }
    }

    crate::initialize_editor_registry();
    let services = crate::editor_services::fixture::services_for_session(EditorSession::new());
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    services.read_play_input(Box::new(CountingPump(std::rc::Rc::clone(&calls))));
    services.forward_play_input();
    assert_eq!(calls.get(), 1);
    services.shutdown();
}

#[path = "editor_services/headless_instanced.rs"]
mod headless_instanced;
