use super::window_updates::{window_state, window_state_of};
use super::*;

use std::sync::{Arc, Mutex};

use acacia_editor::session::SessionDomain;
use acacia_editor::state::EditorPanelSnapshot;
use acacia_inspection::{
    InspectionReply, InspectionRequest, InspectionTransport, InspectionUnavailable, PlaySessionId,
};

/// A connection whose game comes and goes on a thread of its own, the way a
/// client that connects again in the background has it.
#[derive(Clone, Default)]
struct Connection {
    session: Arc<Mutex<Option<PlaySessionId>>>,
    waker: Arc<Mutex<Option<Waker>>>,
}

impl Connection {
    fn set(&self, next: Option<PlaySessionId>) {
        *self.session.lock().unwrap() = next;
        let waker = self.waker.lock().unwrap().clone();
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl InspectionTransport for Connection {
    fn session(&self) -> Option<PlaySessionId> {
        *self.session.lock().unwrap()
    }

    fn set_waker(&self, waker: Waker) {
        let has_session = self.session().is_some();
        *self.waker.lock().unwrap() = Some(waker.clone());
        if has_session {
            waker.wake();
        }
    }

    fn capture(&mut self, _: InspectionRequest) -> InspectionReply {
        Err(InspectionUnavailable::Unsupported)
    }

    fn command(&mut self, _: InspectionRequest) -> InspectionReply {
        Err(InspectionUnavailable::Unsupported)
    }
}

/// A package whose panel shows which game is inspected.
#[derive(Debug, Default)]
struct InspectedGamePanel;

#[derive(Debug, PartialEq)]
struct InspectedGame(Option<PlaySessionId>);

impl SessionDomain for InspectedGamePanel {
    fn project(&self, session: &EditorSession, snapshot: &mut EditorPanelSnapshot) {
        snapshot
            .extensions
            .insert(InspectedGame(session.shown_inspection_session()));
    }
}

#[test]
fn a_tick_publishes_an_inspected_game_that_came_or_went_since_the_last() {
    let mut state = window_state();
    let services = state.services().unwrap().clone();
    let game = Connection::default();
    {
        let mut session = services.session().borrow_mut();
        session.domain_mut::<InspectedGamePanel>();
        session.connect_remote_inspection_transport("127.0.0.1:46000", game.clone());
    }
    let snapshots = services.session().borrow().snapshot_handle();
    let start = Instant::now();
    let mut shown_after = |millis| {
        let published = snapshots.read().snapshot;
        let _host = state.managed_scope();
        state.tick_at(&published, start + Duration::from_millis(millis));
        let now = snapshots.read();
        (now.snapshot.extensions.get::<InspectedGame>().unwrap().0, now.version)
    };
    // The first ticks do what a session that just opened leaves to do.
    shown_after(0);
    shown_after(1);
    let (none, version) = shown_after(2);
    assert_eq!(none, None);

    let first = Some(PlaySessionId::fresh());
    game.set(first);
    assert_eq!(shown_after(3), (first, version + 1), "the game came");
    assert_eq!(shown_after(4), (first, version + 1), "it is still the same game");

    let second = Some(PlaySessionId::fresh());
    game.set(second);
    assert_eq!(shown_after(5), (second, version + 2), "another game took its place");

    game.set(None);
    let built = services.session().borrow().snapshot();
    assert_eq!(
        built.extensions.get::<InspectedGame>().unwrap().0,
        second,
        "a snapshot built before a tick has asked shows what the last tick saw"
    );
    assert_eq!(shown_after(6), (None, version + 3), "the game went");
    assert_eq!(shown_after(7), (None, version + 3));
}

#[test]
fn an_inspection_connection_wakes_the_session_thread_without_a_timer() {
    let mut state = window_state();
    let wakes = Arc::new(Wakes::default());
    state.set_waker(Waker::from(Arc::clone(&wakes)));
    let services = state.services().unwrap().clone();
    let game = Connection::default();
    {
        let mut session = services.session().borrow_mut();
        session.domain_mut::<InspectedGamePanel>();
        session.connect_remote_inspection_transport("127.0.0.1:46000", game.clone());
    }
    let snapshots = services.session().borrow().snapshot_handle();
    let start = Instant::now();
    for millis in 0..3 {
        let published = snapshots.read().snapshot;
        let _host = state.managed_scope();
        state.tick_at(&published, start + Duration::from_millis(millis));
    }

    let before = wakes.count();
    let first = Some(PlaySessionId::fresh());
    game.set(first);
    assert_eq!(
        wakes.count(),
        before + 1,
        "opening an inspection session wakes the resting session thread"
    );

    let published = snapshots.read().snapshot;
    let _host = state.managed_scope();
    state.tick_at(&published, start + Duration::from_millis(4));
    assert_eq!(
        snapshots.read().snapshot.extensions.get::<InspectedGame>().unwrap().0,
        first
    );

    game.set(None);
    assert_eq!(
        wakes.count(),
        before + 2,
        "dropping an inspection session wakes the resting session thread"
    );
}

#[test]
fn an_idle_tick_builds_only_the_snapshot_its_own_check_compares() {
    let mut state = window_state();
    let services = state.services().unwrap().clone();
    let snapshots = services.session().borrow().snapshot_handle();
    let start = Instant::now();
    let mut step = |millis| {
        let published = snapshots.read().snapshot;
        let _host = state.managed_scope();
        state.tick_at(&published, start + Duration::from_millis(millis));
        state.deliver_editor_events();
    };
    // The first ticks do what a session that just opened leaves to do.
    step(0);
    step(1);
    let version = snapshots.version();
    let builds = EditorSession::snapshot_builds();

    step(2);

    assert_eq!(snapshots.version(), version, "the tick had nothing to publish");
    assert_eq!(
        EditorSession::snapshot_builds(),
        builds + 1,
        "telling the events what changed builds no snapshot"
    );
}

#[test]
fn delivering_events_twice_after_one_publish_compares_it_once() {
    let state = window_state();
    let services = state.services().unwrap().clone();
    let _host = state.managed_scope();
    services
        .session()
        .borrow_mut()
        .push_console_entry(acacia_editor::state::ConsoleEntry::warn("told once", "frames"));
    services.session().borrow().publish_snapshot();
    let told = || {
        let page = services
            .agentic_board
            .jobs
            .events()
            .observe(acacia_editor_protocol::agentic::ObserveArguments {
                topic: Some("console.changed".into()),
                limit: Some(16),
                ..Default::default()
            })
            .unwrap();
        page["events"].as_array().unwrap().len()
    };

    state.deliver_editor_events();
    assert_eq!(told(), 1, "the published entry is told");
    let builds = EditorSession::snapshot_builds();
    state.deliver_editor_events();

    assert_eq!(told(), 1);
    assert_eq!(EditorSession::snapshot_builds(), builds);
}

#[test]
fn a_play_tick_that_changes_nothing_publishes_nothing() {
    let mut editor = acacia_editor::state::EditorState::default();
    editor.new_world("assets/worlds/main.acacia");
    let mut state = window_state_of(EditorSession::from_state(editor));
    let services = state.services().unwrap().clone();
    // The services install the play child, so the game of this test replaces it.
    let backend = acacia_editor::test_play_backend::Backend::default();
    let steps = std::sync::Arc::clone(&backend.steps);
    {
        let mut session = services.session().borrow_mut();
        session.install_play_backend(backend).unwrap();
        session.enter_play_mode().unwrap();
    }
    let snapshots = services.session().borrow().snapshot_handle();
    let start = Instant::now();
    let mut step = |millis| {
        let published = snapshots.read().snapshot;
        let _host = state.managed_scope();
        state.tick_at(&published, start + Duration::from_millis(millis));
        state.deliver_editor_events();
    };
    // The first ticks do what entering Play leaves to do.
    step(0);
    step(1);
    let version = snapshots.version();
    let builds = EditorSession::snapshot_builds();
    let stepped = steps.load(std::sync::atomic::Ordering::Acquire);

    step(2);

    assert_eq!(
        steps.load(std::sync::atomic::Ordering::Acquire),
        stepped + 1,
        "the tick stepped the game"
    );
    assert_eq!(
        snapshots.version(),
        version,
        "neither the step nor the tick had anything to publish"
    );
    assert_eq!(
        EditorSession::snapshot_builds(),
        builds + 2,
        "the step compares one snapshot and the tick's own check another"
    );
}

#[test]
fn a_tick_delivers_profiler_frames_without_the_profiler_panel_open() {
    let mut state = window_state();
    let services = state.services().unwrap().clone();
    assert!(!services.dock().borrow().is_profiler_visible());

    let code = crate::test_support::editor_events::Recorder::new(services.session());
    services
        .editor_events
        .connect(code.clone(), &services.session().borrow());
    services
        .editor_events
        .seed_profiler_viewport(services.render().latest_profiler_frame_number());

    services.render().with_viewport(|viewport| {
        viewport
            .reload_world(&acacia_node::NodeFile {
                header: acacia_node::NodeHeader {
                    id: uuid::Uuid::new_v4(),
                    name: "World".into(),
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
            })
            .unwrap();
        let world = viewport.world_mut().expect("fixture viewport has a world");
        if world.get_resource::<acacia_app::ProfilerStateRes>().is_none() {
            world.insert_resource(acacia_app::ProfilerConfigRes(acacia_profiler::ProfilerConfig::default()));
            world.insert_resource(acacia_app::ProfilerStateRes(
                acacia_profiler::ProfilerState::with_target(64, acacia_profiler::ProfilerTarget::EditorViewport),
            ));
        }
        world
            .resource_mut::<acacia_app::ProfilerStateRes>()
            .0
            .push(acacia_profiler::ProfilerFrame {
                frame_number: 25,
                total_us: 900.0,
                dropped_spans: 0,
                phases: acacia_profiler::PhaseTimings::default(),
                systems: vec![],
                spans: vec![],
                counters: vec![],
                gauges: vec![],
                gpu_passes: vec![],
            });
    });

    let snapshots = services.session().borrow().snapshot_handle();
    let published = snapshots.read().snapshot;
    {
        let _host = state.managed_scope();
        state.tick_at(&published, Instant::now());
    }
    let frames: Vec<u64> = code
        .take()
        .into_iter()
        .filter_map(|json| {
            let value: serde_json::Value = serde_json::from_str(&json).unwrap();
            (value["kind"] == "profilerFrameReceived").then(|| value["frame"]["frameNumber"].as_u64().unwrap())
        })
        .collect();
    assert_eq!(frames, [25]);
}

#[test]
fn remote_profiler_keeps_session_thread_awake_only_while_subscribed() {
    use acacia_editor_protocol::events::EditorEventKind;

    let mut state = window_state();
    let services = state.services().unwrap().clone();
    let game = Connection::default();
    game.set(Some(PlaySessionId::fresh()));
    {
        let mut session = services.session().borrow_mut();
        session.connect_remote_inspection_transport("127.0.0.1:46000", game.clone());
        session.set_profiler_target(acacia_profiler::ProfilerTarget::Remote);
    }
    let code = crate::test_support::editor_events::Recorder::new(services.session());
    code.unsubscribe_all();
    services
        .editor_events
        .connect(code.clone(), &services.session().borrow());

    let snapshots = services.session().borrow().snapshot_handle();
    let start = Instant::now();
    let mut step = |millis| {
        let published = snapshots.read().snapshot;
        let _host = state.managed_scope();
        state
            .tick_at(&published, start + Duration::from_millis(millis))
            .unwrap()
    };
    // Settle initial startup ticks.
    step(0);
    step(1);

    let unsubscribed = step(2);
    assert!(!services.observes_remote_profiler());
    assert_eq!(
        unsubscribed.due, None,
        "remote target must not keep the session thread awake without a ProfilerFrameReceived subscriber"
    );

    code.subscribe(EditorEventKind::ProfilerFrameReceived);
    let subscribed = step(3);
    assert!(services.observes_remote_profiler());
    assert_eq!(
        subscribed.due,
        Some(start + Duration::from_millis(3)),
        "subscribing to ProfilerFrameReceived wakes polling for a connected Remote target"
    );

    code.unsubscribe(EditorEventKind::ProfilerFrameReceived);
    let unsubscribed_again = step(4);
    assert!(!services.observes_remote_profiler());
    assert_eq!(
        unsubscribed_again.due, None,
        "unsubscribing from ProfilerFrameReceived lets the session thread rest again"
    );
}
