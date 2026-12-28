//! A tick reads the running world only for a panel that shows it, and
//! reads it again for one once a game on a loop of its own moved on unread.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use acacia_editor::panels::{ASSET_PREVIEW, ASSET_STRUCTURE};
use acacia_editor::play::{
    PlayError, PlayLog, PlayLogLevel, PlayModeBackend, PlayProgress, PlayRunMode, PlaySessionStart, PlaySessionState,
    PlayStepResult, PlayViewport, PlayWorldDiff, PlayWorldQuery,
};
use acacia_editor::presentation::hierarchy::world_hierarchy_rows;
use acacia_node::{NodeData, NodeFile};
use uuid::Uuid;

use super::*;
use crate::render_coordinator::VisibleRenderers;
use crate::test_support::world_view::TestWorldView;
use acacia_editor::test_play_backend::Backend;

fn session(
    backend: impl acacia_editor::play::PlayModeBackend + Send + 'static,
) -> acacia_editor::session::EditorSession {
    crate::initialize_editor_registry();
    acacia_editor::test_play_backend::session(backend)
}

fn render() -> RenderCoordinator {
    RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(TestWorldView::new(1, 1)),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    )
}

fn tick(render: &RenderCoordinator, session: &mut EditorSession, dock: &DockState) -> EditorFrameUpdate {
    let published = session.publish_snapshot();
    render.tick_visible(
        session,
        &published,
        dock,
        &ViewportInput::default(),
        EditorSurfaceMetrics {
            world: None,
            asset_preview: None,
            game_view: None,
        },
        Instant::now(),
    )
}

#[test]
fn a_tick_asks_for_no_world_while_no_panel_shows_it() {
    let backend = Backend::default();
    let snapshots = backend.snapshots.clone();
    let mut session = session(backend);
    session.enter_play_mode().unwrap();
    let render = render();
    let mut dock = DockState::new();
    dock.select_panel(ASSET_PREVIEW);
    dock.select_panel(ASSET_STRUCTURE);
    dock.toggle_panel(INSPECTOR);
    assert!(!dock.is_panel_visible(WORLD_HIERARCHY) && !dock.is_panel_visible(INSPECTOR));
    let entered = snapshots.load(Ordering::SeqCst);

    for _ in 0..3 {
        assert!(!tick(&render, &mut session, &dock).play_world_changed);
    }
    assert_eq!(
        snapshots.load(Ordering::SeqCst),
        entered,
        "no panel shows the running world"
    );

    dock.select_panel(WORLD_HIERARCHY);
    assert!(
        tick(&render, &mut session, &dock).play_world_changed,
        "a Hierarchy shown again reads the world"
    );
    tick(&render, &mut session, &dock);
    assert_eq!(
        snapshots.load(Ordering::SeqCst),
        entered + 1,
        "the editor holds the world it read"
    );
    session.exit_play_mode().unwrap();
    render.shutdown();
}

type Said = Arc<Mutex<PlayProgress>>;

/// A game on a loop of its own, as the play child runs it: it moves on
/// between the polls that read it. The test changes its world the way the
/// game would.
#[derive(Debug, Default)]
struct Looping {
    world: Arc<Mutex<Vec<NodeData>>>,
    /// What the game said, and the error it stopped on, since its last poll.
    said: Said,
    /// What each game made beside this one said, in the order they were made.
    others: Arc<Mutex<Vec<Said>>>,
    /// Whether the world cannot be read.
    torn: Arc<AtomicBool>,
    active: bool,
    input: Arc<Mutex<acacia_editor::play::PlayInputState>>,
    input_reads: Arc<std::sync::atomic::AtomicUsize>,
}

impl PlayModeBackend for Looping {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let PlaySessionStart { world, .. } = start;
        self.active = true;
        *self.world.lock().unwrap() = world.nodes.clone();
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        Ok(PlayStepResult {
            frame: u64::from(frames),
            ..PlayStepResult::default()
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.active = false;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Err(PlayError::backend("the editor reads the world as diffs"))
    }

    fn snapshot_since(&mut self, query: PlayWorldQuery) -> Result<PlayWorldDiff, PlayError> {
        if self.torn.load(Ordering::SeqCst) {
            return Err(PlayError::backend("the world is torn"));
        }
        let nodes = self.world.lock().unwrap().clone();
        Ok(PlayWorldDiff::whole(query, nodes, None))
    }

    fn set_run_mode(&mut self, _mode: PlayRunMode) -> Result<(), PlayError> {
        Ok(())
    }

    fn poll(&mut self, world: Option<PlayWorldQuery>) -> Result<PlayProgress, PlayError> {
        let world = world.map(|query| self.snapshot_since(query));
        let said = std::mem::take(&mut *self.said.lock().unwrap());
        Ok(PlayProgress { world, ..said })
    }

    fn input_state(&self) -> Result<acacia_editor::play::PlayInputState, PlayError> {
        self.input_reads.fetch_add(1, Ordering::SeqCst);
        Ok(self.input.lock().unwrap().clone())
    }

    fn new_instance(&self) -> Option<Box<dyn PlayModeBackend + Send>> {
        let game = Self::default();
        self.others.lock().unwrap().push(Arc::clone(&game.said));
        Some(Box::new(game))
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}

type World = Arc<Mutex<Vec<NodeData>>>;

/// Play on a loop of its own, run by a first tick that draws the scene
/// view and lists the Hierarchy. The Inspector is closed, so only those two
/// read the world.
fn looping() -> (EditorSession, World, RenderCoordinator, DockState) {
    let backend = Looping::default();
    let world = Arc::clone(&backend.world);
    let mut session = session(backend);
    session.enter_play_mode().unwrap();
    let render = render();
    let mut dock = DockState::new();
    dock.toggle_panel(INSPECTOR);
    assert!(dock.is_viewport_visible() && dock.is_panel_visible(WORLD_HIERARCHY));
    tick(&render, &mut session, &dock);
    assert_eq!(hierarchy(&session), ["Root"]);
    (session, world, render, dock)
}

/// A node the game spawns at the root, shaped like the root.
fn spawn(world: &World, name: &str) {
    let mut world = world.lock().unwrap();
    let mut node = world[0].clone();
    node.id = Uuid::new_v4();
    node.name = name.into();
    world.push(node);
}

fn hierarchy(session: &EditorSession) -> Vec<String> {
    world_hierarchy_rows(&session.snapshot())
        .into_iter()
        .map(|row| row.name)
        .collect()
}

#[test]
fn a_hierarchy_shown_again_in_paused_play_lists_what_the_game_did_while_hidden() {
    let (mut session, world, render, mut dock) = looping();
    dock.select_panel(ASSET_PREVIEW);
    assert!(!dock.is_viewport_visible() && !dock.is_game_view_visible());
    tick(&render, &mut session, &dock);
    dock.select_panel(ASSET_STRUCTURE);
    tick(&render, &mut session, &dock);

    spawn(&world, "Bullet");
    tick(&render, &mut session, &dock);
    session.pause_play_mode().unwrap();
    tick(&render, &mut session, &dock);

    dock.select_panel(WORLD_HIERARCHY);
    assert!(
        tick(&render, &mut session, &dock).play_world_changed,
        "the game moved on while nothing read it"
    );
    assert_eq!(hierarchy(&session), ["Root", "Bullet"]);
    session.exit_play_mode().unwrap();
    render.shutdown();
}

#[test]
fn a_shown_hierarchy_follows_a_game_that_runs_while_no_view_draws_it() {
    let (mut session, world, render, mut dock) = looping();
    dock.select_panel(ASSET_PREVIEW);
    tick(&render, &mut session, &dock);

    spawn(&world, "Bullet");
    tick(&render, &mut session, &dock);
    assert_eq!(hierarchy(&session), ["Root", "Bullet"]);
    session.exit_play_mode().unwrap();
    render.shutdown();
}

#[test]
fn pausing_reads_what_the_game_did_after_its_last_poll() {
    let (mut session, world, render, dock) = looping();

    spawn(&world, "Bullet");
    session.pause_play_mode().unwrap();
    assert!(tick(&render, &mut session, &dock).play_world_changed);
    assert_eq!(hierarchy(&session), ["Root", "Bullet"]);
    session.exit_play_mode().unwrap();
    render.shutdown();
}

fn console(session: &EditorSession) -> Vec<String> {
    session
        .snapshot()
        .console_entries
        .iter()
        .map(|entry| entry.message.clone())
        .collect()
}

/// A game on a loop of its own runs whether or not a view draws it, so what
/// it logs and the error it stops on reach the Console with both views
/// hidden, from the first tick on.
#[test]
fn a_game_no_view_draws_still_logs_to_the_console() {
    let backend = Looping::default();
    let said = Arc::clone(&backend.said);
    let mut session = session(backend);
    session.enter_play_mode().unwrap();
    let render = render();
    let mut dock = DockState::new();
    dock.select_panel(ASSET_PREVIEW);
    assert!(!dock.is_viewport_visible() && !dock.is_game_view_visible());

    said.lock().unwrap().logs = vec![PlayLog::new(PlayLogLevel::Info, "wave 1", "Spawner")];
    tick(&render, &mut session, &dock);
    assert!(console(&session).iter().any(|line| line == "wave 1"));

    said.lock().unwrap().runtime_error = Some("Spawner.Update threw".to_string());
    let update = tick(&render, &mut session, &dock);
    let error = update.surfaces.play_error.expect("the error the game stopped on");
    assert!(error.contains("Spawner.Update threw"), "{error}");
    assert_ne!(session.play_session_state(), PlaySessionState::Playing);
    session.exit_play_mode().unwrap();
    render.shutdown();
}

/// Play with a server it cannot go on without, and two clients. The Hierarchy
/// reads the world of the server.
struct Match {
    _project: tempfile::TempDir,
    session: EditorSession,
    server: Said,
    red: Said,
    blue: Said,
    torn: Arc<AtomicBool>,
    render: RenderCoordinator,
    dock: DockState,
}

impl Match {
    fn start() -> Self {
        crate::initialize_editor_registry();
        let project = tempfile::tempdir().unwrap();
        let root = project.path().join("match");
        EditorSession::create_project(&root, None).unwrap();
        let manifest = acacia_project::manifest::find_project_manifest(std::path::Path::new(&root)).unwrap();
        let mut plans = std::fs::read_to_string(&manifest).unwrap();
        plans.push_str(
            "\n[[plans.match.instance]]\nname = \"server\"\nessential = true\n\
             \n[[plans.match.instance]]\nname = \"red\"\n\
             \n[[plans.match.instance]]\nname = \"blue\"\n",
        );
        std::fs::write(&manifest, plans).unwrap();
        let (mut session, _) = EditorSession::open_project(&root, None).unwrap();
        let backend = Looping::default();
        let (server, others, torn) = (
            Arc::clone(&backend.said),
            Arc::clone(&backend.others),
            Arc::clone(&backend.torn),
        );
        session.install_play_backend(backend).unwrap();
        session.enter_play_plan(Some("match")).unwrap();
        let clients = others.lock().unwrap().clone();
        let [red, blue] = <[Said; 2]>::try_from(clients).unwrap();
        let mut game = Self {
            _project: project,
            session,
            server,
            red,
            blue,
            torn,
            render: render(),
            dock: DockState::new(),
        };
        assert_eq!(game.tick(), None);
        game
    }

    /// The error a tick reports.
    fn tick(&mut self) -> Option<String> {
        tick(&self.render, &mut self.session, &self.dock).surfaces.play_error
    }

    fn stop(mut self) {
        self.session.exit_play_mode().unwrap();
        self.render.shutdown();
    }
}

fn throw(game: &Said, error: &str) {
    game.lock().unwrap().runtime_error = Some(error.to_owned());
}

#[test]
fn a_game_that_ends_alone_is_named_and_play_goes_on() {
    let mut game = Match::start();

    throw(&game.blue, "Hud.Update threw");
    assert_eq!(
        game.tick().as_deref(),
        Some("'blue' ended, play goes on: Play failed: Hud.Update threw")
    );
    assert_eq!(game.session.play_session_state(), PlaySessionState::Playing);
    assert_eq!(game.tick(), None, "a game ends once");
    game.stop();
}

#[test]
fn a_failure_the_game_survives_does_not_say_that_it_ended() {
    let mut game = Match::start();

    game.torn.store(true, Ordering::SeqCst);
    throw(&game.red, "Hud.Update threw");
    assert_eq!(
        game.tick().as_deref(),
        Some(
            "server: Play world update failed: the world is torn; \
             'red' ended, play goes on: Play failed: Hud.Update threw"
        )
    );
    assert_eq!(game.session.play_session_state(), PlaySessionState::Playing);
    game.stop();
}

#[test]
fn play_that_ends_with_a_game_says_that_it_stopped() {
    let mut game = Match::start();

    throw(&game.server, "Rules.Update threw");
    assert_eq!(
        game.tick().as_deref(),
        Some("play stopped: server: Play failed: Rules.Update threw")
    );
    assert!(!game.session.play_session_state().can_toggle_pause());
    game.stop();
}

#[test]
fn play_of_one_game_stops_with_it_and_not_with_a_world_it_cannot_read() {
    let backend = Looping::default();
    let (said, torn) = (Arc::clone(&backend.said), Arc::clone(&backend.torn));
    let mut session = session(backend);
    session.enter_play_mode().unwrap();
    let render = render();
    let dock = DockState::new();
    let failure = |session: &mut EditorSession| tick(&render, session, &dock).surfaces.play_error;
    assert_eq!(failure(&mut session), None);

    torn.store(true, Ordering::SeqCst);
    assert_eq!(
        failure(&mut session).as_deref(),
        Some("Play world update failed: the world is torn")
    );
    throw(&said, "Rules.Update threw");
    assert_eq!(
        failure(&mut session).as_deref(),
        Some("play stopped: Play failed: Rules.Update threw")
    );
    session.exit_play_mode().unwrap();
    render.shutdown();
}

#[test]
fn input_debugger_fetches_visible_changes_and_clears_on_exit() {
    use acacia_editor::{
        panels::INPUT_DEBUGGER,
        play::{PlayInputAction, PlayInputTraceEntry, PlayInputUser},
    };
    let backend = Looping::default();
    let input = Arc::clone(&backend.input);
    let reads = Arc::clone(&backend.input_reads);
    let mut session = session(backend);
    session.enter_play_mode().unwrap();
    let render = render();
    let mut dock = DockState::new();
    tick(&render, &mut session, &dock);
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    {
        let mut state = input.lock().unwrap();
        state.users.push(PlayInputUser {
            index: 0,
            ..Default::default()
        });
        state.actions.push(PlayInputAction {
            user: 0,
            map: "Gameplay".into(),
            action: "Jump".into(),
            phase: "Performed".into(),
            value: "Bool(true)".into(),
            handlers: Vec::new(),
        });
    }
    dock.select_panel(INPUT_DEBUGGER);
    assert!(dock.is_panel_visible(INPUT_DEBUGGER));
    assert!(tick(&render, &mut session, &dock).play_input_changed);
    assert_eq!(
        session.publish_snapshot().play_input_state.actions[0].value,
        "Bool(true)"
    );
    assert!(!tick(&render, &mut session, &dock).play_input_changed);
    dock.select_panel(acacia_editor::panels::LOG);
    let before = reads.load(Ordering::SeqCst);
    input.lock().unwrap().actions[0].value = "Bool(false)".into();
    assert!(!tick(&render, &mut session, &dock).play_input_changed);
    assert_eq!(reads.load(Ordering::SeqCst), before);
    session.pause_play_mode().unwrap();
    dock.select_panel(INPUT_DEBUGGER);
    assert!(tick(&render, &mut session, &dock).play_input_changed);
    assert_eq!(
        session.publish_snapshot().play_input_state.actions[0].value,
        "Bool(false)"
    );
    input.lock().unwrap().trace.push(PlayInputTraceEntry {
        sequence: 1,
        phase: "Started".into(),
        ..Default::default()
    });
    assert!(tick(&render, &mut session, &dock).play_input_changed);
    assert_eq!(session.play_input_snapshot().trace.len(), 1);
    session.set_play_input_trace_paused(true);
    {
        let mut input = input.lock().unwrap();
        input.trace.push(PlayInputTraceEntry {
            sequence: 2,
            phase: "Canceled".into(),
            ..Default::default()
        });
        input.actions[0].phase = "Canceled".into();
    }
    assert!(tick(&render, &mut session, &dock).play_input_changed);
    assert_eq!(session.play_input_snapshot().trace.len(), 1);
    assert_eq!(session.play_input_snapshot().actions[0].phase, "Canceled");
    session.set_play_input_trace_paused(false);
    assert!(tick(&render, &mut session, &dock).play_input_changed);
    assert_eq!(session.play_input_snapshot().trace.len(), 2);
    session.set_play_input_trace_paused(true);
    session.exit_play_mode().unwrap();
    assert!(session.publish_snapshot().play_input_state.actions.is_empty());
    assert!(session.play_input_snapshot().trace.is_empty());
    assert!(!session.play_input_trace_paused());
    render.shutdown();
}
