use super::*;
use crate::test_play_backend::Backend;

fn services() -> EditorServices {
    let (_, logs) = acacia_console::LogCollector::channel();
    EditorServices::new(EditorServiceInputs {
        session: Rc::new(RefCell::new(crate::test_play_backend::session(
            Backend::default(),
        ))),
        managed_editor: Rc::default(),
        dock: DockState::new(),
        renderers: VisibleRenderers {
            viewport: ViewportRenderer::new_without_gpu(1, 1),
            asset_preview: ViewportRenderer::new_without_gpu(1, 1),
            game_view: ViewportRenderer::new_without_gpu(1, 1),
        },
        thumbnail_renderer: ViewportRenderer::new_without_gpu(1, 1),
        logs,
    })
    .unwrap()
}

#[test]
fn shutdown_stops_play_and_rejects_work_while_session_handles_survive() {
    let services = services();
    let session = Rc::clone(services.session());
    session
        .borrow_mut()
        .install_play_backend(Backend::default())
        .unwrap();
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
    session
        .borrow_mut()
        .install_play_backend(Backend::default())
        .unwrap();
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

/// Services playing on a backend that records what it is sent, reading the
/// scripted pad 100.
#[cfg(feature = "editor-package-acacia-input")]
fn playing_with_a_pad() -> (
    EditorServices,
    crate::test_play_backend::Pad,
    std::sync::Arc<std::sync::Mutex<Vec<acacia_editor::play::PlayInput>>>,
) {
    let services = services();
    let backend = Backend::default();
    let inputs = std::sync::Arc::clone(&backend.inputs);
    services
        .session()
        .borrow_mut()
        .install_play_backend(backend)
        .unwrap();
    let pad = crate::test_play_backend::Pad::default();
    pad.connect(100);
    services.read_gamepads(crate::play_gamepads::PlayGamepads::new(Box::new(
        pad.clone(),
    )));
    (services, pad, inputs)
}

#[cfg(feature = "editor-package-acacia-input")]
#[test]
fn gamepad_button_reaches_the_child_while_the_game_view_is_unfocused() {
    use crate::input_focus::InputContext;
    use crate::test_play_backend::gamepad_inputs;
    use acacia_editor::dock::controller::DockWindow;
    use acacia_editor::play::PlayGamepadValue;
    let (services, pad, inputs) = playing_with_a_pad();
    let session = Rc::clone(services.session());

    pad.button(100, "South", true);
    services.forward_gamepads();
    session.borrow_mut().enter_play_mode().unwrap();
    services.forward_gamepads();
    assert!(
        gamepad_inputs(&inputs).is_empty(),
        "a press before Play is not kept for it"
    );

    let press = |held: bool| {
        pad.button(100, "South", held);
        services.forward_gamepads();
        gamepad_inputs(&inputs).pop()
    };
    let south = |held| Some((100, "South".to_owned(), PlayGamepadValue::Button(held)));
    assert!(!session.borrow().play_viewport().focused);
    assert_eq!(press(false), south(false), "nothing holds the input");
    services.claim_input(DockWindow::Main, InputContext::Text);
    assert_eq!(press(true), south(true), "a text field holds the input");
    services.claim_input(DockWindow::Main, InputContext::Viewport);
    assert_eq!(press(false), south(false), "the Scene view holds the input");
    services.claim_input(DockWindow::Main, InputContext::Game);
    assert_eq!(press(true), south(true), "the Game View holds the input");

    pad.axis(100, "LeftStickX", -0.5);
    services.forward_gamepads();
    assert_eq!(
        gamepad_inputs(&inputs).pop(),
        Some((100, "LeftStickX".to_owned(), PlayGamepadValue::Axis(-0.5)))
    );
    services.shutdown();
}

/// The editor has one Game View, so the one focused last is that one,
/// wherever it is docked: focus that moves to another window, or a window
/// that closes, leaves the pads with its game.
#[cfg(feature = "editor-package-acacia-input")]
#[test]
fn gamepads_go_to_the_game_view_focused_last() {
    use crate::input_focus::InputContext;
    use crate::test_play_backend::gamepad_inputs;
    use acacia_editor::dock::controller::DockWindow;
    use acacia_editor::play::PlayGamepadValue;
    let (services, pad, inputs) = playing_with_a_pad();
    let session = Rc::clone(services.session());
    session.borrow_mut().enter_play_mode().unwrap();
    let floating = DockWindow::Floating("game".to_owned());
    services.claim_input(floating.clone(), InputContext::Game);
    assert!(session.borrow().play_viewport().focused);

    let press = |held: bool| {
        pad.button(100, "East", held);
        services.forward_gamepads();
        gamepad_inputs(&inputs).pop()
    };
    let east = |held| Some((100, "East".to_owned(), PlayGamepadValue::Button(held)));
    services.claim_input(DockWindow::Main, InputContext::Viewport);
    assert!(!session.borrow().play_viewport().focused);
    assert_eq!(press(true), east(true), "focus moved to another window");
    services.claim_input(floating.clone(), InputContext::Game);
    services.clear_window_input(&floating);
    assert!(!session.borrow().play_viewport().focused);
    assert_eq!(press(false), east(false), "the Game View's window let go");
    services.shutdown();
}

#[test]
fn console_and_profiler_actions_publish_results_into_the_shared_session() {
    let services = services();
    let before = services.session().borrow().snapshot().console_entries.len();
    services.submit_console_command("  ");
    assert_eq!(
        services.session().borrow().snapshot().console_entries.len(),
        before
    );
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
    assert!(
        !services
            .session()
            .borrow()
            .presentation()
            .profiler
            .follow_live
    );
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
    services.export_trace(
        services.prepare_trace_export(),
        &directory.path().join("profile.json"),
    );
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
    let response: acacia_editor_protocol::EditorHostResponse =
        serde_json::from_str(&invalid.line.json).unwrap();
    assert!(!response.is_success());
    services.session().borrow_mut().activate_tool("move");
    let request = acacia_editor_protocol::EditorHostRequest::new(
        acacia_editor_protocol::routes::api::UNDO_EDITOR_UNDO_UNDO,
    );
    let outcome = dispatch_line(
        &host,
        &services,
        metrics,
        &serde_json::to_string(&request).unwrap(),
    );
    assert!(
        outcome
            .line
            .hints
            .contains(&acacia_editor::session::EditorRefreshHint::World)
    );
    assert_eq!(
        services.session().borrow().snapshot().active_tool.as_str(),
        "select"
    );
    assert!(!outcome.dock_changed);
    let request = acacia_editor_protocol::EditorHostRequest::new(
        acacia_editor_protocol::routes::api::DOCK_SELECT_PANEL,
    )
    .with_argument(
        "panel",
        acacia_editor_protocol::EditorHostValue::String(acacia_editor::panels::PROFILER.to_owned()),
    );
    let outcome = dispatch_line(
        &host,
        &services,
        metrics,
        &serde_json::to_string(&request).unwrap(),
    );
    let response: acacia_editor_protocol::EditorHostResponse =
        serde_json::from_str(&outcome.line.json).unwrap();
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
    ) -> Result<
        acacia_editor::project::PlatformBuildParams,
        acacia_editor::project::PlatformBuildError,
    > {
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
    ) -> Result<
        acacia_editor::project::PlatformBuildSummary,
        acacia_editor::project::PlatformBuildError,
    > {
        self.built.lock().unwrap().push(params.clone());
        Err(acacia_editor::project::PlatformBuildError::Failed { code: Some(1) })
    }
}

#[test]
fn build_player_route_starts_a_job_with_processors_around_it() {
    use crate::editor_events::tests::Recorder;
    use acacia_editor::session::{EditorJobId, EditorJobStatus};
    use acacia_editor_protocol::{EditorHostRequest, EditorHostValue, routes::api};

    let heard = |code: &Recorder| -> Vec<serde_json::Value> {
        code.take()
            .iter()
            .map(|json| serde_json::from_str(json).unwrap())
            .collect()
    };
    let names = |heard: &[serde_json::Value]| -> Vec<String> {
        heard
            .iter()
            .map(|json| {
                json.get("kind")
                    .unwrap_or(&json["stage"])
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect()
    };
    // The project enables no platform-build package: the agent's direct build
    // needs none.
    let project = tempfile::tempdir().unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Build", project.path().display().to_string(), "Loaded");
    let services = crate::startup::tests::services_for_session(EditorSession::from_state(state));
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
    let request =
        EditorHostRequest::new(api::BUILD_BUILD_PLAYER).with_argument("target", "web".into());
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
        .with_argument("headless", true.into());
    let started = services.dispatch(&host, metrics, &request);
    services.deliver_editor_events();

    assert!(started.is_success(), "{started:?}");
    let Some(EditorHostValue::Object(value)) = &started.value else {
        panic!("a started build answers with its job: {started:?}");
    };
    let job = EditorJobId::from_u64(value["jobId"].as_u64().expect("a job id"));
    let before = heard(&code);
    assert_eq!(names(&before), ["preprocess", "buildStarted"]);
    assert_eq!(before[0]["build"]["outputPath"], "artifacts/player");
    assert_eq!(
        before[0]["build"]["startupNodeAsset"],
        "assets/start.acacia"
    );
    assert_eq!(before[0]["build"]["aot"], true);

    // What the frame loop does once the job ends.
    let report = services
        .background
        .wait_player_build(services.session(), job)
        .unwrap();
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
    assert_eq!(
        options.startup_node_asset.as_deref(),
        Some("assets/start.acacia")
    );
    assert_eq!(options.aot, Some(true));
    assert!(
        options.headless,
        "a headless request builds the server player"
    );
    let ended = services.session().borrow().job(job).expect("the job");
    assert_eq!(ended.status, EditorJobStatus::Failed);
    assert_eq!(
        ended.message,
        acacia_editor::project::PlatformBuildError::Failed { code: Some(1) }.to_string(),
        "whoever follows the job learns why it failed"
    );
    services.shutdown_with_host();
}

#[cfg(feature = "editor-package-acacia-tilemap3d")]
#[path = "editor_services/tilemap3d.rs"]
mod tilemap3d;
