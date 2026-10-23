use super::*;
use acacia_editor::{
    play::{
        PlayCursor, PlayCursorLock, PlayError, PlayInput, PlayModeBackend, PlaySessionState,
        PlayStepResult, PlayTextInput, PlayViewport,
    },
    session::EditorSession,
    state::EditorState,
};
use acacia_editor_ui::workflow::EditorWorkflow;
use acacia_node::NodeFile;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};

#[derive(Debug, Default)]
pub(super) struct Backend {
    world: Option<NodeFile>,
    steps: Arc<AtomicUsize>,
    /// Whether a step fails.
    broken: Arc<AtomicBool>,
    /// The cursor the game asks its window for.
    pub(super) cursor: Arc<Mutex<PlayCursor>>,
    /// The text input the game asks its window for.
    pub(super) text_input: Arc<Mutex<PlayTextInput>>,
    /// The input the editor sent the game, in order.
    pub(super) inputs: Arc<Mutex<Vec<PlayInput>>>,
    pub(super) pending_input: Arc<Mutex<acacia_input::injection::PendingInput>>,
}

impl PlayModeBackend for Backend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(
        &mut self,
        world: &NodeFile,
        _project_root: &std::path::Path,
    ) -> Result<PlayStepResult, PlayError> {
        self.world = Some(world.clone());
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        if self.broken.load(Ordering::SeqCst) {
            return Err(PlayError::backend("the step broke"));
        }
        self.steps.fetch_add(frames as usize, Ordering::SeqCst);
        Ok(PlayStepResult::default())
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.world = None;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.world.clone().ok_or(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        self.world.is_some()
    }

    fn scripts_loaded(&self) -> bool {
        false
    }

    fn cursor(&self) -> PlayCursor {
        *self.cursor.lock().unwrap()
    }

    fn text_input(&self) -> PlayTextInput {
        *self.text_input.lock().unwrap()
    }

    fn send_input(&mut self, input: PlayInput) -> Result<(), PlayError> {
        if let PlayInput::Keys(keys) = &input {
            self.pending_input.lock().unwrap().queue_keyboard_held(keys);
        }
        // A freed cursor reads free to the game, as it does in the play child.
        if input == PlayInput::FreeCursor {
            let mut cursor = self.cursor.lock().unwrap();
            *cursor = PlayCursor {
                icon: cursor.icon,
                ..PlayCursor::FREE
            };
        }
        self.inputs.lock().unwrap().push(input);
        Ok(())
    }
}

fn state(app: &App, entity: acacia_core::Entity, id: &str) -> (bool, bool, bool) {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let handle = document.element_handle(id).unwrap();
    let active = document
        .classes_at(document.resolve(handle).unwrap())
        .iter()
        .any(|class| class == "active");
    (
        acacia_ui::presentation_visible(document, handle).unwrap(),
        acacia_ui::presentation_enabled(document, handle).unwrap(),
        active,
    )
}

fn press(app: &mut App, entity: acacia_core::Entity, id: &str) {
    let point = menus::point(app, entity, id, None);
    click_at(app, point);
}

fn play_state(thread: &SessionThread) -> PlaySessionState {
    thread.handle().read().snapshot.play_session_state
}

/// A project with one world, playing on `backend`.
pub(super) fn project(
    backend: Backend,
) -> (tempfile::TempDir, App, SessionThread, acacia_core::Entity) {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(
        temp.path().join("acacia.toml"),
        "[project]\nname = \"transport\"\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut editor = EditorState::default();
    editor.set_project("Transport", temp.path().display().to_string(), "Loaded");
    editor.new_world("assets/worlds/main.acacia");
    let (mut app, thread, entity) = service_fixture_with(EditorSession::from_state(editor));
    thread
        .handle()
        .with_session(move |session| session.install_play_backend(backend))
        .unwrap()
        .unwrap();
    run_until_idle(&mut app);
    (temp, app, thread, entity)
}

/// Press play and wait out the build check until play mode runs.
pub(super) fn enter(app: &mut App, thread: &SessionThread, entity: acacia_core::Entity) {
    press(app, entity, "world-transport-play");
    for _ in 0..200 {
        if play_state(thread) == PlaySessionState::Playing {
            break;
        }
        thread
            .handle()
            .with_services(|services| {
                services
                    .play_presentation()
                    .advance_build_check(services.background(), None)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            })
            .unwrap()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(play_state(thread), PlaySessionState::Playing);
}

#[test]
fn transport_pill_floats_over_both_views_and_drives_play_mode() {
    let backend = Backend::default();
    let steps = backend.steps.clone();
    let (_temp, mut app, thread, entity) = project(backend);
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = |id: &str| {
            acacia_ui::presentation_element_rect(
                &app.world,
                document,
                document.element_handle(id).unwrap(),
            )
            .unwrap()
        };
        let view = rect("world-input");
        let pill = rect("world-transport");
        assert_eq!((pill.width.get(), pill.height.get()), (66.0, 24.0));
        assert_eq!(pill.x + 66.0, view.x + view.width.get() - 8.0);
        assert_eq!(pill.y, view.y + 8.0);
        assert!(document.element_handle("game-transport-play").is_some());
    }
    assert_eq!(
        state(&app, entity, "world-transport-play"),
        (true, true, false)
    );
    assert!(!state(&app, entity, "world-transport-stop").0);
    assert_eq!(
        state(&app, entity, "world-transport-pause"),
        (true, false, false)
    );
    assert_eq!(
        state(&app, entity, "world-transport-step"),
        (true, false, false)
    );

    app.world.resource_mut::<EditorWorkflow>().is_building = true;
    run_until_idle(&mut app);
    assert_eq!(
        state(&app, entity, "world-transport-play"),
        (true, false, false)
    );
    app.world.resource_mut::<EditorWorkflow>().is_building = false;
    run_until_idle(&mut app);

    enter(&mut app, &thread, entity);
    run_until_idle(&mut app);
    assert!(!state(&app, entity, "world-transport-play").0);
    assert_eq!(
        state(&app, entity, "world-transport-stop"),
        (true, true, true)
    );
    assert_eq!(
        state(&app, entity, "world-transport-pause"),
        (true, true, false)
    );
    assert_eq!(
        state(&app, entity, "world-transport-step"),
        (true, false, false)
    );

    press(&mut app, entity, "world-transport-pause");
    assert_eq!(play_state(&thread), PlaySessionState::Paused);
    assert_eq!(
        state(&app, entity, "world-transport-pause"),
        (true, true, true)
    );
    assert_eq!(
        state(&app, entity, "world-transport-step"),
        (true, true, false)
    );

    let before = steps.load(Ordering::SeqCst);
    press(&mut app, entity, "world-transport-step");
    assert_eq!(steps.load(Ordering::SeqCst), before + 1);
    assert_eq!(play_state(&thread), PlaySessionState::Paused);

    press(&mut app, entity, "world-transport-stop");
    assert_eq!(play_state(&thread), PlaySessionState::Stopped);
    assert_eq!(
        state(&app, entity, "world-transport-play"),
        (true, true, false)
    );
    assert!(!state(&app, entity, "world-transport-stop").0);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Play gives the Game View the keyboard, as Unity's Game View takes focus on
/// entering Play, so the game starts focused, and Stop gives the keyboard back
/// to the panel that had it, unless a press during Play moved it.
#[test]
fn play_focuses_the_game_view_and_stop_gives_the_keyboard_back() {
    let (_temp, mut app, thread, entity) = project(Backend::default());
    let filter = press_focus::focus_the_filter(&mut app, entity);
    let frame = {
        let store = app.world.resource::<UiDocumentStore>();
        store
            .get(entity)
            .unwrap()
            .element_handle("game-input")
            .unwrap()
    };
    let game_focused = |thread: &SessionThread| {
        thread
            .handle()
            .with_session(|session| session.play_viewport().focused)
            .unwrap()
    };
    enter(&mut app, &thread, entity);
    // Entering Play shows the Game View's tab, as the host's dock does.
    activity::show(&mut app, "game-view");
    assert_eq!(
        press_focus::focused(&app),
        Some(frame),
        "Play gives the Game View the keyboard"
    );
    assert!(game_focused(&thread), "the game starts focused");
    press(&mut app, entity, "game-transport-stop");
    assert_eq!(play_state(&thread), PlaySessionState::Stopped);
    assert_eq!(
        press_focus::focused(&app),
        Some(filter),
        "Stop gives the keyboard back to the panel that had it"
    );
    assert!(!game_focused(&thread));

    activity::show(&mut app, "viewport");
    enter(&mut app, &thread, entity);
    activity::show(&mut app, "game-view");
    assert_eq!(press_focus::focused(&app), Some(frame));
    let status = menus::point(&app, entity, "status", None);
    click_at(&mut app, status);
    let pressed = press_focus::focused(&app);
    assert_ne!(pressed, Some(frame));
    press(&mut app, entity, "game-transport-stop");
    assert_eq!(play_state(&thread), PlaySessionState::Stopped);
    assert_eq!(
        press_focus::focused(&app),
        pressed,
        "Stop leaves the keyboard where a press during Play put it"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A play action that fails is reported in the console as a `play` error,
/// where the Log and the Debugger's Errors rows read it, as Slint reports
/// every failed transport action; no toast tells it.
#[test]
fn a_failed_play_action_is_reported_in_the_console() {
    let backend = Backend::default();
    let broken = backend.broken.clone();
    let (_temp, mut app, thread, entity) = project(backend);
    enter(&mut app, &thread, entity);
    run_until_idle(&mut app);
    press(&mut app, entity, "world-transport-pause");
    assert_eq!(play_state(&thread), PlaySessionState::Paused);
    broken.store(true, Ordering::SeqCst);
    press(&mut app, entity, "world-transport-step");
    run_until_idle(&mut app);
    let error = thread
        .handle()
        .read()
        .snapshot
        .console_entries
        .iter()
        .rev()
        .find(|entry| entry.level == acacia_editor::state::ConsoleLevel::Error)
        .map(|entry| (entry.source.clone(), entry.message.clone()));
    let (source, message) = error.expect("the failure is in the console");
    assert_eq!(source, "play");
    assert!(message.contains("the step broke"), "{message}");
    let debugger = activity::rows(&app, entity, "debugger");
    assert_eq!(debugger.len(), 3, "the Debugger lists the play error");
    let store = app.world.resource::<UiDocumentStore>();
    let toasts = acacia_ui::presentation_collection(
        store.get(entity).unwrap(),
        acacia_ui_api::UiCollectionId::from_name("notifications"),
    )
    .unwrap_or_default();
    assert!(toasts.is_empty(), "no toast tells it");
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The cursor the window holds once the platform applied the commands the
/// shell queued, as its grab and whether it shows.
pub(super) fn held_cursor(app: &mut App) -> (acacia_app::CursorLockMode, bool) {
    let queued = std::mem::take(
        &mut app
            .world
            .resource_mut::<acacia_window::WindowCommands>()
            .queue,
    );
    let windows = app.world.resource_mut::<Windows>();
    let state = windows.get_mut(PRIMARY_WINDOW_ID).unwrap();
    for command in &queued {
        state.record_pointer_command(command);
    }
    (state.cursor_grab, state.cursor_visible)
}

/// While the Game View has the keyboard in Play, its window holds the cursor
/// the game asks for, as Unity's Game View does, and a window that loses
/// focus or a Play that ends frees it.
#[test]
fn the_game_view_holds_the_game_cursor_while_it_has_the_keyboard() {
    let backend = Backend::default();
    *backend.cursor.lock().unwrap() = PlayCursor {
        visible: false,
        lock: PlayCursorLock::Locked,
        ..PlayCursor::FREE
    };
    let (_temp, mut app, thread, entity) = project(backend);
    let free = (acacia_app::CursorLockMode::None, true);
    let locked = (acacia_app::CursorLockMode::Locked, false);
    let step = |thread: &SessionThread| {
        thread
            .handle()
            .with_session(|session| session.step_play_mode(1).map(|_| ()))
            .unwrap()
            .unwrap();
    };
    assert_eq!(held_cursor(&mut app), free, "no game asks for a cursor");

    enter(&mut app, &thread, entity);
    activity::show(&mut app, "game-view");
    step(&thread);
    run_until_idle(&mut app);
    let game = menus::point(&app, entity, "game-input", None);
    pointer_frame(&mut app, game, false);
    run_until_idle(&mut app);
    assert_eq!(
        held_cursor(&mut app),
        locked,
        "the Game View holds the cursor the game asks for"
    );

    window_focus(&mut app, false);
    run_until_idle(&mut app);
    assert_eq!(
        held_cursor(&mut app),
        free,
        "a window without focus frees it"
    );
    window_focus(&mut app, true);
    click_at(&mut app, game);
    assert_eq!(
        held_cursor(&mut app),
        locked,
        "a click into the Game View gives it the keyboard and the game its cursor"
    );

    thread
        .handle()
        .with_session(|session| session.exit_play_mode().map(|_| ()))
        .unwrap()
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(held_cursor(&mut app), free, "leaving Play frees it");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
