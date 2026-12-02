use std::path::Path;
use std::sync::{Arc, Mutex};

use acacia_app::{App, ProfilerStateRes};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue, routes::api};
use acacia_inspection::{InspectionRegistry, InspectionReply, InspectionRequest, InspectionTransport, PlaySessionId};
use acacia_node::NodeFile;
use acacia_profiler::{FrameRecord, PhaseTimings, SystemTiming};

use crate::{
    play::{PlayError, PlayModeBackend, PlayStepResult, PlayViewport},
    presentation::{EditorProfilerTarget, ProfilerView},
    session::EditorSession,
};

use super::{EditorFixture, object};

struct InspectedApp {
    registry: InspectionRegistry,
    app: App,
    active: bool,
    session: Option<PlaySessionId>,
}

impl InspectedApp {
    fn new(seed_frames: &[u64]) -> Self {
        let registry = InspectionRegistry::from_linked();
        let mut app = App::new();
        registry.prepare(&mut app);
        {
            let state = &mut app.world.resource_mut::<ProfilerStateRes>().0;
            for &frame in seed_frames {
                state.push(FrameRecord {
                    frame_number: frame,
                    total_us: 2_000.0 + frame as f64 * 100.0,
                    phases: PhaseTimings::default(),
                    systems: vec![SystemTiming {
                        name: format!("sys_{frame}"),
                        phase: "Update".to_owned(),
                        duration_us: 500.0,
                        thread_index: 0,
                    }],
                    spans: vec![],
                    gpu_passes: vec![],
                });
            }
        }
        Self {
            registry,
            app,
            active: false,
            session: Some(PlaySessionId::fresh()),
        }
    }
}

struct MockPlayBackend(Arc<Mutex<InspectedApp>>);

impl std::fmt::Debug for MockPlayBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("MockPlayBackend").finish()
    }
}

impl PlayModeBackend for MockPlayBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, _world: &NodeFile, _project_root: &Path) -> Result<PlayStepResult, PlayError> {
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
        let InspectedApp {
            registry,
            app,
            active: _,
            session,
        } = &mut *guard;
        registry.answer_command(*session, 1, request, &mut app.world)
    }
}

struct MockRemoteTransport(Arc<Mutex<InspectedApp>>);

impl InspectionTransport for MockRemoteTransport {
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
        let InspectedApp {
            registry,
            app,
            active: _,
            session,
        } = &mut *guard;
        registry.answer_command(*session, 1, request, &mut app.world)
    }
}

fn world_session(backend: MockPlayBackend) -> EditorSession {
    let mut state = crate::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    session.install_play_backend(backend).unwrap();
    session
}

fn obj(value: &EditorHostValue) -> &std::collections::BTreeMap<String, EditorHostValue> {
    match value {
        EditorHostValue::Object(map) => map,
        other => panic!("expected object: {other:?}"),
    }
}

fn list(value: &EditorHostValue) -> &[EditorHostValue] {
    match value {
        EditorHostValue::List(items) => items,
        other => panic!("expected list: {other:?}"),
    }
}

#[test]
fn profiler_view_auto_switches_on_play_and_respects_pin_and_remote() {
    let mut view = ProfilerView::default();
    view.select_frame(99);
    assert!(view.auto_switch_play(true));
    assert_eq!(view.target, EditorProfilerTarget::PlayMode);
    assert_eq!(view.selected, None, "switching to Play clears stale Edit selection");

    view.select_frame(5);
    assert!(view.auto_switch_play(false));
    assert_eq!(view.target, EditorProfilerTarget::EditorViewport);
    assert_eq!(view.selected, None, "switching back to Edit clears Play selection");

    view.set_target(EditorProfilerTarget::EditorViewport, true);
    view.select_frame(7);
    assert!(!view.auto_switch_play(true));
    assert_eq!(view.target, EditorProfilerTarget::EditorViewport);
    assert_eq!(view.selected, Some(7));

    view.set_target(EditorProfilerTarget::Remote, true);
    assert!(!view.auto_switch_play(true));
    assert_eq!(view.target, EditorProfilerTarget::Remote);
    assert!(!view.auto_switch_play(false));
    assert_eq!(view.target, EditorProfilerTarget::Remote);
}

#[test]
fn profiler_routes_switch_targets_and_inspect_play_and_remote() {
    let play_world = Arc::new(Mutex::new(InspectedApp::new(&[10, 11])));
    let remote_world = Arc::new(Mutex::new(InspectedApp::new(&[201, 202, 203])));
    let mut host = EditorFixture::with_session(world_session(MockPlayBackend(Arc::clone(&play_world))));
    host.session
        .connect_remote_inspection_transport("127.0.0.1:45123", MockRemoteTransport(Arc::clone(&remote_world)));

    let target = host.dispatch(EditorHostRequest::new(api::DIAGNOSTICS_EDITOR_PROFILER_TARGET));
    assert_eq!(target.value.unwrap().as_str(), Some("EditorViewport"));

    host.session.enter_play_mode().unwrap();
    assert_eq!(host.session.profiler_target(), EditorProfilerTarget::PlayMode);

    let play_snap = host.dispatch(EditorHostRequest::new(api::DIAGNOSTICS_EDITOR_PROFILER_GET_SNAPSHOT));
    assert!(play_snap.is_success(), "{play_snap:?}");
    let summaries = list(&obj(play_snap.value.as_ref().unwrap())["summaries"]);
    assert_eq!(summaries.len(), 2);

    let cfg = object([
        ("enabled", true.into()),
        ("detailLevel", "Detailed".into()),
        ("gpuProfiling", true.into()),
        ("ringBufferCapacity", 500_u64.into()),
    ]);
    let set_cfg =
        host.dispatch(EditorHostRequest::new(api::DIAGNOSTICS_EDITOR_PROFILER_CONFIG).with_argument("value", cfg));
    assert!(set_cfg.is_success(), "{set_cfg:?}");
    let cfg_val = set_cfg.value.unwrap();
    let cfg_obj = obj(&cfg_val);
    assert_eq!(cfg_obj["enabled"].as_bool(), Some(true));
    assert_eq!(cfg_obj["detailLevel"].as_str(), Some("Detailed"));
    assert_eq!(cfg_obj["gpuProfiling"].as_bool(), Some(true));

    assert!(
        host.dispatch(EditorHostRequest::new(api::DIAGNOSTICS_EDITOR_PROFILER_PAUSE))
            .is_success()
    );
    let paused_cfg = host
        .dispatch(EditorHostRequest::new(api::DIAGNOSTICS_EDITOR_PROFILER_CONFIG))
        .value
        .unwrap();
    assert_eq!(obj(&paused_cfg)["enabled"].as_bool(), Some(false));
    assert!(
        host.dispatch(EditorHostRequest::new(api::DIAGNOSTICS_EDITOR_PROFILER_RESUME))
            .is_success()
    );

    let switch_remote = host.dispatch(
        EditorHostRequest::new(api::DIAGNOSTICS_EDITOR_PROFILER_TARGET).with_argument("value", "Remote".into()),
    );
    assert_eq!(switch_remote.value.unwrap().as_str(), Some("Remote"));

    let frame = host.dispatch(
        EditorHostRequest::new(api::DIAGNOSTICS_EDITOR_PROFILER_GET_FRAME).with_argument("frameId", 202_u64.into()),
    );
    assert!(frame.is_success(), "{frame:?}");
    let frame_val = frame.value.unwrap();
    assert_eq!(obj(&frame_val)["frameNumber"].as_u64(), Some(202));

    let range = object([("startFrame", 201_u64.into()), ("endFrame", 202_u64.into())]);
    let frames = host.dispatch(
        EditorHostRequest::new(api::DIAGNOSTICS_EDITOR_PROFILER_GET_FRAMES).with_argument("range", range.clone()),
    );
    let frames_val = frames.value.unwrap();
    assert_eq!(list(&frames_val).len(), 2);

    let trace = host.dispatch(
        EditorHostRequest::new(api::DIAGNOSTICS_EDITOR_PROFILER_EXPORT_CHROME_TRACE).with_argument("range", range),
    );
    let trace_str = trace.value.unwrap().as_str().unwrap().to_owned();
    assert!(trace_str.contains("sys_201"));
    assert!(!trace_str.contains("sys_203"));

    assert!(
        host.dispatch(EditorHostRequest::new(api::DIAGNOSTICS_EDITOR_PROFILER_CLEAR))
            .is_success()
    );
    let after_clear = host.dispatch(
        EditorHostRequest::new(api::DIAGNOSTICS_EDITOR_PROFILER_GET_FRAME).with_argument("frameId", 202_u64.into()),
    );
    assert!(!after_clear.is_success());

    host.session.disconnect_remote_inspection();
    let disconnected = host.dispatch(EditorHostRequest::new(api::DIAGNOSTICS_EDITOR_PROFILER_GET_SNAPSHOT));
    assert!(!disconnected.is_success());
    let _ = EditorHostValue::Null;
}
