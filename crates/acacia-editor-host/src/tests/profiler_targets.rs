use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acacia_app::{App, ProfilerPlugin, ProfilerStateRes};
use acacia_editor::dock::controller::DockState;
use acacia_editor::panels::PROFILER;
use acacia_editor::play::{PlayError, PlayModeBackend, PlaySessionStart, PlayStepResult, PlayViewport};
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, routes::api};
use acacia_inspection::{InspectionRegistry, InspectionReply, InspectionRequest, InspectionTransport, PlaySessionId};
use acacia_node::NodeFile;
use acacia_profiler::{PhaseTimings, ProfilerDetailLevel, ProfilerFrame, ProfilerTarget};

use crate::editor_services::{EditorServiceInputs, EditorServices};
use crate::render_coordinator::tick::EditorSurfaceMetrics;
use crate::render_coordinator::{RenderCoordinator, VisibleRenderers};
use crate::test_support::world_view::TestWorldView;
use crate::viewport_input::ViewportInput;
use crate::world_view::{WorldView, WorldViews};

struct InspectedTarget {
    registry: InspectionRegistry,
    app: App,
    active: bool,
    session: Option<PlaySessionId>,
}

impl InspectedTarget {
    fn new(frame: u64) -> Self {
        let mut app = App::new();
        app.add_plugin(acacia_inspection::profiler_provider::ProfilerInspectionPlugin);
        let registry = InspectionRegistry::from_world(&app.world);
        registry.prepare(&mut app);
        app.world.resource_mut::<ProfilerStateRes>().0.push(ProfilerFrame {
            frame_number: frame,
            total_us: 3_500.0,
            dropped_spans: 0,
            phases: PhaseTimings::default(),
            systems: vec![],
            spans: vec![],
            counters: vec![],
            gauges: vec![],
            gpu_passes: vec![],
        });
        Self {
            registry,
            app,
            active: false,
            session: Some(PlaySessionId::fresh()),
        }
    }
}

struct PlayBackend(Arc<Mutex<InspectedTarget>>);

impl std::fmt::Debug for PlayBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("PlayBackend").finish()
    }
}

impl PlayModeBackend for PlayBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, _start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let mut guard = self.0.lock().unwrap();
        guard.active = true;
        guard.session = Some(PlaySessionId::fresh());
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, _frames: u32) -> Result<PlayStepResult, PlayError> {
        Ok(PlayStepResult::default())
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        let mut guard = self.0.lock().unwrap();
        guard.active = false;
        guard.session = None;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Err(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        self.0.lock().unwrap().active
    }

    fn scripts_loaded(&self) -> bool {
        false
    }

    fn inspection_session(&self) -> Option<PlaySessionId> {
        self.0.lock().unwrap().session
    }

    fn inspect(&mut self, request: InspectionRequest) -> InspectionReply {
        let guard = self.0.lock().unwrap();
        guard
            .registry
            .answer_capture(guard.session, 1, request, &guard.app.world)
    }

    fn inspection_command(&mut self, request: InspectionRequest) -> InspectionReply {
        let mut guard = self.0.lock().unwrap();
        let InspectedTarget {
            registry,
            app,
            active: _,
            session,
        } = &mut *guard;
        registry.answer_command(*session, 1, request, &mut app.world)
    }
}

struct RemoteTransport(Arc<Mutex<InspectedTarget>>);

impl InspectionTransport for RemoteTransport {
    fn session(&self) -> Option<PlaySessionId> {
        self.0.lock().unwrap().session
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        let guard = self.0.lock().unwrap();
        guard
            .registry
            .answer_capture(guard.session, 1, request, &guard.app.world)
    }

    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        let mut guard = self.0.lock().unwrap();
        let InspectedTarget {
            registry,
            app,
            active: _,
            session,
        } = &mut *guard;
        registry.answer_command(*session, 1, request, &mut app.world)
    }
}

fn viewport_with_profiler(frame_number: u64) -> TestWorldView {
    let mut view = TestWorldView::new(1, 1);
    let world_file = NodeFile {
        header: acacia_node::NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: "World".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: acacia_node::NodeSettings::default(),
        },
        nodes: vec![acacia_node::NodeData {
            id: uuid::Uuid::new_v4(),
            name: "World".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(acacia_node::TransformData3D::default()),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };
    view.reload_world(&world_file).unwrap();
    let mut app = App::new();
    app.add_plugin(ProfilerPlugin);
    app.world.resource_mut::<ProfilerStateRes>().0.push(ProfilerFrame {
        frame_number,
        total_us: 1_250.0,
        dropped_spans: 0,
        phases: PhaseTimings {
            update: Duration::from_micros(1_250),
            ..Default::default()
        },
        systems: vec![],
        spans: vec![],
        counters: vec![],
        gauges: vec![],
        gpu_passes: vec![],
    });
    if let Some(world) = view.world_mut() {
        let config = app.world.remove_resource::<acacia_app::ProfilerConfigRes>().unwrap();
        let state = app.world.remove_resource::<ProfilerStateRes>().unwrap();
        world.insert_resource(config);
        world.insert_resource(state);
    }
    view
}

#[test]
fn render_tick_switches_profiler_sources_across_viewport_play_and_remote() {
    crate::initialize_editor_registry();
    let play_world = Arc::new(Mutex::new(InspectedTarget::new(77)));
    let remote_world = Arc::new(Mutex::new(InspectedTarget::new(333)));

    let mut session = acacia_editor::test_play_backend::session(PlayBackend(Arc::clone(&play_world)));
    session.connect_remote_inspection_transport("127.0.0.1:46000", RemoteTransport(Arc::clone(&remote_world)));

    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(viewport_with_profiler(11)),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    );
    let mut dock = DockState::default();
    dock.select_panel(PROFILER);
    let metrics = EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    };

    let published = session.publish_snapshot();
    let edit_tick = render.tick_visible(
        &mut session,
        &published,
        &dock,
        &ViewportInput::default(),
        metrics,
        Instant::now(),
    );
    let edit_profiler = edit_tick.profiler.unwrap();
    assert_eq!(edit_profiler.target, ProfilerTarget::EditorViewport);
    assert_eq!(edit_profiler.snapshot.selected_frame.unwrap().frame_number, 11);

    session.enter_play_mode().unwrap();
    let published = session.publish_snapshot();
    let play_tick = render.tick_visible(
        &mut session,
        &published,
        &dock,
        &ViewportInput::default(),
        metrics,
        Instant::now(),
    );
    let play_profiler = play_tick.profiler.unwrap();
    assert_eq!(play_profiler.target, ProfilerTarget::PlayMode);
    assert_eq!(play_profiler.snapshot.selected_frame.unwrap().frame_number, 77);

    session.exit_play_mode().unwrap();
    let published = session.publish_snapshot();
    let returned_tick = render.tick_visible(
        &mut session,
        &published,
        &dock,
        &ViewportInput::default(),
        metrics,
        Instant::now(),
    );
    let returned = returned_tick.profiler.unwrap();
    assert_eq!(returned.target, ProfilerTarget::EditorViewport);
    assert_eq!(returned.snapshot.selected_frame.unwrap().frame_number, 11);

    session.set_profiler_target(ProfilerTarget::Remote);
    let published = session.publish_snapshot();
    let remote_tick = render.tick_visible(
        &mut session,
        &published,
        &dock,
        &ViewportInput::default(),
        metrics,
        Instant::now(),
    );
    let remote_profiler = remote_tick.profiler.unwrap();
    assert_eq!(remote_profiler.target, ProfilerTarget::Remote);
    assert_eq!(remote_profiler.snapshot.selected_frame.unwrap().frame_number, 333);
}

/// The services of `session`, whose Scene view has profiled frame 42.
fn services_of(session: EditorSession) -> EditorServices {
    services_with(session, viewport_with_profiler(42))
}

/// The services of `session`, whose Scene view is `viewport`.
fn services_with(session: EditorSession, viewport: TestWorldView) -> EditorServices {
    let (_, logs) = acacia_console::LogCollector::channel();
    EditorServices::new(EditorServiceInputs {
        session: Rc::new(RefCell::new(session)),
        managed_editor: Default::default(),
        dock: DockState::new(),
        world_views: Some(WorldViews {
            viewport: Box::new(viewport),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
            thumbnails: Box::new(TestWorldView::new(1, 1)),
        }),
        logs,
    })
    .unwrap()
}

/// What the Console shows of exports that failed.
fn export_errors(services: &EditorServices) -> Vec<String> {
    let snapshot = services.session().borrow().snapshot();
    snapshot
        .console_entries
        .iter()
        .filter(|entry| entry.message.contains("Failed to export the profile"))
        .map(|entry| entry.message.clone())
        .collect()
}

#[test]
fn a_profile_is_written_to_its_file_or_the_console_says_why_not() {
    crate::initialize_editor_registry();
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let services = services_of(EditorSession::from_state(state));
    let directory = tempfile::tempdir().unwrap();
    services.export_trace(
        services.prepare_trace_export().unwrap(),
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
    let path = directory.path().join("profile.json");
    services.export_trace(services.prepare_trace_export().unwrap(), &path);
    let trace: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let phases: Vec<_> = trace
        .as_array()
        .unwrap()
        .iter()
        .map(|event| (event["name"].as_str(), event["dur"].as_f64()))
        .collect();
    assert_eq!(phases, [(Some("Update"), Some(1_250.0))], "the frame's one timed phase");
    assert_eq!(export_errors(&services), [""; 0]);
    services.shutdown();
}

#[test]
fn a_profile_without_frames_is_not_exported_and_the_console_says_so() {
    crate::initialize_editor_registry();
    let play_world = Arc::new(Mutex::new(InspectedTarget::new(77)));
    play_world
        .lock()
        .unwrap()
        .app
        .world
        .resource_mut::<ProfilerStateRes>()
        .0
        .clear();
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let services = services_with(EditorSession::from_state(state), TestWorldView::new(1, 1));
    {
        let mut session = services.session().borrow_mut();
        session.install_play_backend(PlayBackend(play_world)).unwrap();
        session.enter_play_mode().unwrap();
    }
    let refused = "Failed to export the profile: the profiler has recorded no frames";

    assert!(
        services.prepare_trace_export().is_none(),
        "the Scene view profiled nothing"
    );
    assert_eq!(export_errors(&services), [refused]);
    services.set_profiler_target(ProfilerTarget::PlayMode);
    assert!(services.prepare_trace_export().is_none(), "the game profiled nothing");
    assert_eq!(export_errors(&services), [refused, refused]);
    services.shutdown();
}

#[test]
fn a_profile_play_cannot_give_is_not_exported_and_the_console_says_why() {
    crate::initialize_editor_registry();
    let play_world = Arc::new(Mutex::new(InspectedTarget::new(77)));
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let services = services_of(EditorSession::from_state(state));
    {
        let mut session = services.session().borrow_mut();
        session.install_play_backend(PlayBackend(play_world)).unwrap();
        session.enter_play_mode().unwrap();
    }
    services.set_profiler_target(ProfilerTarget::PlayMode);
    assert!(
        services.prepare_trace_export().is_some(),
        "a running game has a profile"
    );
    assert_eq!(export_errors(&services), [""; 0]);

    services.session().borrow_mut().exit_play_mode().unwrap();
    services.set_profiler_target(ProfilerTarget::PlayMode);

    assert!(services.prepare_trace_export().is_none(), "no game runs");
    let errors = export_errors(&services);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("no play session is running"), "{errors:?}");
    services.shutdown();
}

#[test]
fn live_services_dispatch_editor_profiler_routes_on_viewport() {
    crate::initialize_editor_registry();
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let services = services_of(EditorSession::from_state(state));
    let host = acacia_editor::host::EditorHost::new();
    let metrics = EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    };

    let snap = services.dispatch(
        &host,
        metrics,
        &EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_GET_SNAPSHOT),
    );
    assert!(snap.is_success(), "{snap:?}");
    let summaries = snap.value.unwrap();
    let map = match summaries {
        acacia_editor_protocol::EditorHostValue::Object(map) => map,
        other => panic!("expected object: {other:?}"),
    };
    let selected = match map.get("selectedFrame") {
        Some(acacia_editor_protocol::EditorHostValue::Object(detail)) => detail,
        other => panic!("expected detail: {other:?}"),
    };
    assert_eq!(selected.get("frameNumber").and_then(|v| v.as_u64()), Some(42));

    let resume = services.dispatch(
        &host,
        metrics,
        &EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_RESUME),
    );
    assert!(resume.is_success());
    assert!(services.render().profiler_config().enabled);

    services.set_profiler_detail_level(ProfilerDetailLevel::Detailed);
    assert_eq!(
        services.render().profiler_config().detail_level,
        ProfilerDetailLevel::Detailed
    );
}
