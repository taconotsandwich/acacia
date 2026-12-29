use std::sync::{Arc, Mutex};

use acacia_app::{App, ProfilerStateRes};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue, routes::api};
use acacia_inspection::{
    InspectToken, InspectionRegistry, InspectionReply, InspectionRequest, InspectionTransport, PlaySessionId,
    RemoteInspectConfig, RemoteInspectionServer,
};
use acacia_node::NodeFile;
use acacia_profiler::{CounterRecord, GaugeRecord, PhaseTimings, ProfilerFrame, ProfilerTarget, SystemTiming};

use crate::{
    play::{PlayError, PlayModeBackend, PlaySessionStart, PlayStepResult, PlayViewport},
    presentation::ProfilerView,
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
        let mut app = App::new();
        app.add_plugin(acacia_inspection::profiler_provider::ProfilerInspectionPlugin);
        let registry = InspectionRegistry::from_world(&app.world);
        registry.prepare(&mut app);
        {
            let state = &mut app.world.resource_mut::<ProfilerStateRes>().0;
            for &frame in seed_frames {
                state.push(ProfilerFrame {
                    frame_number: frame,
                    total_us: 2_000.0 + frame as f64 * 100.0,
                    dropped_spans: 0,
                    phases: PhaseTimings::default(),
                    systems: vec![SystemTiming {
                        name: format!("sys_{frame}"),
                        phase: "Update".to_owned(),
                        start_us: 0.0,
                        duration_us: 500.0,
                        thread_index: 0,
                        exclusive: false,
                    }],
                    spans: vec![],
                    counters: vec![CounterRecord {
                        name: "entities".to_owned(),
                        value: frame as i64,
                    }],
                    gauges: vec![GaugeRecord {
                        name: "fps".to_owned(),
                        value: 60.0,
                    }],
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
    assert_eq!(view.target, ProfilerTarget::PlayMode);
    assert_eq!(view.selected, None, "switching to Play clears stale Edit selection");

    view.select_frame(5);
    assert!(view.auto_switch_play(false));
    assert_eq!(view.target, ProfilerTarget::EditorViewport);
    assert_eq!(view.selected, None, "switching back to Edit clears Play selection");

    view.set_target(ProfilerTarget::EditorViewport, true);
    view.select_frame(7);
    assert!(!view.auto_switch_play(true));
    assert_eq!(view.target, ProfilerTarget::EditorViewport);
    assert_eq!(view.selected, Some(7));

    view.set_target(ProfilerTarget::Remote, true);
    assert!(!view.auto_switch_play(true));
    assert_eq!(view.target, ProfilerTarget::Remote);
    assert!(!view.auto_switch_play(false));
    assert_eq!(view.target, ProfilerTarget::Remote);
}

#[test]
fn profiler_routes_switch_targets_and_inspect_play_and_remote() {
    let play_world = Arc::new(Mutex::new(InspectedApp::new(&[10, 11])));
    let remote_world = Arc::new(Mutex::new(InspectedApp::new(&[201, 202, 203])));
    let mut host = EditorFixture::with_session(world_session(MockPlayBackend(Arc::clone(&play_world))));
    host.session
        .connect_remote_inspection_transport("127.0.0.1:45123", MockRemoteTransport(Arc::clone(&remote_world)));

    let target = host.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_TARGET));
    assert_eq!(target.value.unwrap().as_str(), Some("EditorViewport"));

    host.session.enter_play_mode().unwrap();
    assert_eq!(host.session.profiler_target(), ProfilerTarget::PlayMode);

    let play_snap = host.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_GET_SNAPSHOT));
    assert!(play_snap.is_success(), "{play_snap:?}");
    let snap_obj = obj(play_snap.value.as_ref().unwrap());
    assert_eq!(snap_obj["target"].as_str(), Some("PlayMode"));
    let summaries = list(&snap_obj["summaries"]);
    assert_eq!(summaries.len(), 2);
    let selected = obj(&snap_obj["selectedFrame"]);
    assert_eq!(
        list(&selected["counters"])[0],
        object([("name", "entities".into()), ("value", EditorHostValue::I64(11))])
    );
    assert_eq!(obj(&list(&selected["gauges"])[0])["name"].as_str(), Some("fps"));

    let cfg = object([
        ("enabled", true.into()),
        ("detailLevel", "Detailed".into()),
        ("gpuProfiling", true.into()),
        ("ringBufferCapacity", 500_u64.into()),
    ]);
    let set_cfg =
        host.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_CONFIG).with_argument("value", cfg));
    assert!(set_cfg.is_success(), "{set_cfg:?}");
    let cfg_val = set_cfg.value.unwrap();
    let cfg_obj = obj(&cfg_val);
    assert_eq!(cfg_obj["enabled"].as_bool(), Some(true));
    assert_eq!(cfg_obj["detailLevel"].as_str(), Some("Detailed"));
    assert_eq!(cfg_obj["gpuProfiling"].as_bool(), Some(true));

    assert!(
        host.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_PAUSE))
            .is_success()
    );
    let paused_cfg = host
        .dispatch(EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_CONFIG))
        .value
        .unwrap();
    assert_eq!(obj(&paused_cfg)["enabled"].as_bool(), Some(false));
    assert!(
        host.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_RESUME))
            .is_success()
    );

    let switch_remote = host
        .dispatch(EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_TARGET).with_argument("value", "Remote".into()));
    assert_eq!(switch_remote.value.unwrap().as_str(), Some("Remote"));

    let frame = host.dispatch(
        EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_GET_FRAME).with_argument("frameId", 202_u64.into()),
    );
    assert!(frame.is_success(), "{frame:?}");
    let frame_val = frame.value.unwrap();
    assert_eq!(obj(&frame_val)["frameNumber"].as_u64(), Some(202));

    let range = object([("startFrame", 201_u64.into()), ("endFrame", 202_u64.into())]);
    let frames = host.dispatch(
        EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_GET_FRAMES).with_argument("range", range.clone()),
    );
    let frames_val = frames.value.unwrap();
    assert_eq!(list(&frames_val).len(), 2);

    let trace = host.dispatch(
        EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_EXPORT_CHROME_TRACE).with_argument("range", range),
    );
    let trace_str = trace.value.unwrap().as_str().unwrap().to_owned();
    assert!(trace_str.contains("sys_201"));
    assert!(!trace_str.contains("sys_203"));

    assert!(
        host.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_CLEAR))
            .is_success()
    );
    let after_clear = host.dispatch(
        EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_GET_FRAME).with_argument("frameId", 202_u64.into()),
    );
    assert!(!after_clear.is_success());

    host.session.disconnect_remote_inspection();
    let disconnected = host.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_GET_SNAPSHOT));
    assert!(!disconnected.is_success());
    let _ = EditorHostValue::Null;
}

/// A game that records a frame after each answer it gives.
struct RecordingTransport {
    game: MockRemoteTransport,
    answers: Arc<Mutex<usize>>,
}

impl RecordingTransport {
    /// A frame with so many records that an answer holds only this one.
    fn record(app: &mut App, frame_number: u64) {
        app.world.resource_mut::<ProfilerStateRes>().0.push(ProfilerFrame {
            frame_number,
            total_us: 1_000.0,
            dropped_spans: 0,
            phases: PhaseTimings::default(),
            systems: vec![],
            spans: vec![],
            counters: vec![
                CounterRecord {
                    name: format!("draws_{frame_number}"),
                    value: 1,
                };
                5_000
            ],
            gauges: vec![],
            gpu_passes: vec![],
        });
    }
}

impl InspectionTransport for RecordingTransport {
    fn session(&self) -> Option<PlaySessionId> {
        self.game.session()
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        let mut answers = self.answers.lock().unwrap();
        *answers += 1;
        assert!(*answers < 20, "the game is asked for as long as it records frames");
        let reply = self.game.capture(request);
        Self::record(&mut self.game.0.lock().unwrap().app, 100 + *answers as u64);
        reply
    }

    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        self.game.command(request)
    }
}

#[test]
fn a_trace_has_every_frame_the_game_held_when_it_was_asked() {
    let mut game = InspectedApp::new(&[]);
    for frame_number in 1..=3 {
        RecordingTransport::record(&mut game.app, frame_number);
    }
    let answers = Arc::new(Mutex::new(0));
    let mut session = EditorSession::default();
    session.connect_remote_inspection_transport(
        "127.0.0.1:45123",
        RecordingTransport {
            game: MockRemoteTransport(Arc::new(Mutex::new(game))),
            answers: Arc::clone(&answers),
        },
    );

    let trace = session
        .inspect_profiler_chrome_trace(ProfilerTarget::Remote, 0, u64::MAX)
        .unwrap();

    let events: Vec<serde_json::Value> = serde_json::from_str(&trace).unwrap();
    let mut names: Vec<&str> = events.iter().map(|event| event["name"].as_str().unwrap()).collect();
    names.dedup();
    assert_eq!(names, ["draws_1", "draws_2", "draws_3"]);
    assert_eq!(
        *answers.lock().unwrap(),
        4,
        "one answer names the newest frame, and each frame has its own"
    );
}

#[test]
fn snapshots_show_one_inspected_game_until_the_session_follows_it() {
    let mut session = EditorSession::default();
    let game = Arc::new(Mutex::new(InspectedApp::new(&[])));
    let first = game.lock().unwrap().session;
    session.connect_remote_inspection_transport("127.0.0.1:45123", MockRemoteTransport(Arc::clone(&game)));
    assert_eq!(session.shown_inspection_session(), first, "connecting publishes");
    assert!(!session.follow_inspection_session());

    let second = Some(PlaySessionId::fresh());
    game.lock().unwrap().session = second;
    assert_eq!(
        session.active_inspection_session(),
        second,
        "a request names the game there is"
    );
    assert_eq!(session.shown_inspection_session(), first);
    assert!(session.follow_inspection_session());
    assert_eq!(session.shown_inspection_session(), second);
    assert!(!session.follow_inspection_session());

    game.lock().unwrap().session = None;
    session.publish_snapshot();
    assert_eq!(
        session.shown_inspection_session(),
        None,
        "a publish shows what there is"
    );
    assert!(!session.follow_inspection_session());
}

#[test]
fn a_game_without_frames_gives_an_empty_trace() {
    let mut session = EditorSession::default();
    let game = Arc::new(Mutex::new(InspectedApp::new(&[])));
    session.connect_remote_inspection_transport("127.0.0.1:45123", MockRemoteTransport(game));

    let trace = session.inspect_profiler_chrome_trace(ProfilerTarget::Remote, 0, u64::MAX);

    assert_eq!(trace.unwrap(), "[]");
}

#[test]
fn default_remote_connector_shares_live_tcp_session_across_profiler_and_play_routes() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    let mut inspected = InspectedApp::new(&[500, 501]);
    let session_id = inspected.session.expect("seeded remote session");
    let config = RemoteInspectConfig::new("127.0.0.1:0".parse().unwrap(), InspectToken::generate());
    let server = RemoteInspectionServer::bind(config, session_id, inspected.registry).expect("bind remote server");
    let announcement = server.endpoint_announcement();
    let stop = Arc::new(AtomicBool::new(false));
    let pump_stop = Arc::clone(&stop);
    let pump_server = server.clone();
    let pump_handle = std::thread::spawn(move || {
        while !pump_stop.load(Ordering::Relaxed) {
            pump_server.drain(&mut inspected.app.world, 501);
            std::thread::sleep(Duration::from_millis(5));
        }
    });

    let mut state = crate::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));
    host.session
        .connect_remote_inspection(&announcement)
        .expect("default TCP connector dials RemoteInspectionServer");
    assert!(host.session.is_remote_inspection_connected());
    assert_eq!(host.session.remote_inspection_session(), Some(session_id));

    let switch = host
        .dispatch(EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_TARGET).with_argument("value", "Remote".into()));
    assert_eq!(switch.value.unwrap().as_str(), Some("Remote"));

    let snap = host.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_PROFILER_GET_SNAPSHOT));
    assert!(snap.is_success(), "{snap:?}");
    let snap_obj = obj(snap.value.as_ref().unwrap());
    assert_eq!(snap_obj["target"].as_str(), Some("Remote"));
    assert_eq!(obj(&snap_obj["selectedFrame"])["frameNumber"].as_u64(), Some(501));

    let shared_session = host.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_PLAY_SESSION));
    assert_eq!(
        obj(shared_session.value.as_ref().unwrap())["session"].as_str(),
        Some(session_id.to_string().as_str())
    );

    host.session.disconnect_remote_inspection();
    stop.store(true, Ordering::Relaxed);
    server.shutdown();
    pump_handle.join().expect("join remote pump thread");
}

#[test]
fn session_passes_its_waker_to_every_connected_remote_inspection_transport() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Wake, Waker};

    struct Count(AtomicUsize);
    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct WakingTransport {
        session: Arc<Mutex<Option<PlaySessionId>>>,
        waker: Arc<Mutex<Option<Waker>>>,
    }
    impl InspectionTransport for WakingTransport {
        fn session(&self) -> Option<PlaySessionId> {
            *self.session.lock().unwrap()
        }
        fn set_waker(&self, waker: Waker) {
            let active = self.session().is_some();
            *self.waker.lock().unwrap() = Some(waker.clone());
            if active {
                waker.wake();
            }
        }
    }

    let count = Arc::new(Count(AtomicUsize::new(0)));
    let mut session = EditorSession::default();
    session.wake_on_remote_inspection(Waker::from(Arc::clone(&count)));

    let remote_session = Arc::new(Mutex::new(None));
    let remote_waker = Arc::new(Mutex::new(None));
    session.connect_remote_inspection_transport(
        "127.0.0.1:45123",
        WakingTransport {
            session: Arc::clone(&remote_session),
            waker: Arc::clone(&remote_waker),
        },
    );
    assert!(remote_waker.lock().unwrap().is_some());
    assert_eq!(count.0.load(Ordering::SeqCst), 0);

    let first = PlaySessionId::fresh();
    *remote_session.lock().unwrap() = Some(first);
    remote_waker.lock().unwrap().as_ref().unwrap().wake_by_ref();
    assert_eq!(count.0.load(Ordering::SeqCst), 1);

    // Setting a new waker forwards it to the already-connected transport.
    let next_count = Arc::new(Count(AtomicUsize::new(0)));
    session.wake_on_remote_inspection(Waker::from(Arc::clone(&next_count)));
    assert_eq!(next_count.0.load(Ordering::SeqCst), 1);
}

#[test]
fn profiler_inspection_session_key_tracks_active_play_and_remote_sessions() {
    let play_world = Arc::new(Mutex::new(InspectedApp::new(&[1])));
    let remote_world = Arc::new(Mutex::new(InspectedApp::new(&[2])));
    let mut session = world_session(MockPlayBackend(Arc::clone(&play_world)));

    for target in [
        ProfilerTarget::EditorViewport,
        ProfilerTarget::PlayMode,
        ProfilerTarget::Remote,
    ] {
        assert!(!session.has_profiler_inspection_session(target));
        assert_eq!(session.profiler_inspection_session_key(target), None);
    }

    session.connect_remote_inspection_transport("127.0.0.1:45123", MockRemoteTransport(Arc::clone(&remote_world)));
    assert!(!session.has_profiler_inspection_session(ProfilerTarget::EditorViewport));
    assert!(!session.has_profiler_inspection_session(ProfilerTarget::PlayMode));
    assert!(session.has_profiler_inspection_session(ProfilerTarget::Remote));
    let remote_key = session
        .profiler_inspection_session_key(ProfilerTarget::Remote)
        .expect("connected remote session has a key");
    assert!(!remote_key.is_empty());

    session.enter_play_mode().unwrap();
    assert!(session.has_profiler_inspection_session(ProfilerTarget::PlayMode));
    let first_play_key = session
        .profiler_inspection_session_key(ProfilerTarget::PlayMode)
        .expect("running play session has a key");
    assert_ne!(first_play_key, remote_key);

    session.exit_play_mode().unwrap();
    assert!(!session.has_profiler_inspection_session(ProfilerTarget::PlayMode));
    assert_eq!(session.profiler_inspection_session_key(ProfilerTarget::PlayMode), None);

    session.enter_play_mode().unwrap();
    let second_play_key = session
        .profiler_inspection_session_key(ProfilerTarget::PlayMode)
        .expect("restarted play session has a key");
    assert_ne!(second_play_key, first_play_key);

    session.disconnect_remote_inspection();
    assert!(!session.has_profiler_inspection_session(ProfilerTarget::Remote));
    assert_eq!(session.profiler_inspection_session_key(ProfilerTarget::Remote), None);
}
