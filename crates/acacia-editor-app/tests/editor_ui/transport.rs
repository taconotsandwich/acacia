use super::*;
use acacia_editor::{
    play::{PlayCursor, PlaySessionState},
    session::EditorSession,
    state::EditorState,
};
use acacia_editor_ui::workflow::EditorWorkflow;
use std::sync::atomic::Ordering;

#[path = "transport/backend.rs"]
mod backend;
pub(super) use backend::{Backend, Stage};

pub(super) fn state(app: &App, entity: acacia_core::Entity, id: &str) -> (bool, bool, bool) {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let handle = document.element_handle(&app.world, id).unwrap();
    let active = document
        .classes_at(&app.world, document.resolve(&app.world, handle).unwrap())
        .iter()
        .any(|class| class == "active");
    (
        !acacia_ui_mount::presentation_hidden(&app.world, document, handle).unwrap(),
        acacia_ui_mount::presentation_enabled(&app.world, document, handle).unwrap(),
        active,
    )
}

pub(super) fn press(app: &mut App, entity: acacia_core::Entity, id: &str) {
    let point = menus::point(app, entity, id, None);
    click_at(app, point);
}

pub(super) fn play_state(thread: &SessionThread) -> PlaySessionState {
    thread.handle().read().snapshot.play_session_state
}

/// A project with one world and no plan, playing on `backend`.
pub(super) fn project(backend: Backend) -> (tempfile::TempDir, App, SessionThread, acacia_core::Entity) {
    project_with(backend, "")
}

/// [`project`] with `plans` in its manifest.
pub(super) fn project_with(
    backend: Backend,
    plans: &str,
) -> (tempfile::TempDir, App, SessionThread, acacia_core::Entity) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    write_manifest(temp.path(), plans);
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

/// Write the project's manifest with `plans`.
pub(super) fn write_manifest(project: &std::path::Path, plans: &str) {
    let manifest = format!(
        "[project]\nname = \"transport\"\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n{plans}"
    );
    std::fs::write(project.join("acacia.toml"), manifest).unwrap();
}

/// Press play and wait out the build check until play mode runs.
pub(super) fn enter(app: &mut App, thread: &SessionThread, entity: acacia_core::Entity) {
    try_enter(app, thread, entity).unwrap();
}

/// [`enter`], or the reason Play was refused with.
pub(super) fn try_enter(app: &mut App, thread: &SessionThread, entity: acacia_core::Entity) -> Result<(), String> {
    press(app, entity, "world-transport-play");
    for _ in 0..200 {
        if play_state(thread) == PlaySessionState::Playing {
            return Ok(());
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
            .unwrap()?;
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the build check left Play {:?}", play_state(thread));
}

#[test]
fn transport_pill_floats_over_both_views_and_drives_play_mode() {
    let backend = Backend::default();
    let steps = backend.steps.clone();
    let (_temp, mut app, thread, entity) = project(backend);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = |id: &str| {
            acacia_ui_mount::presentation_element_rect(
                &app.world,
                document,
                document.element_handle(&app.world, id).unwrap(),
            )
            .unwrap()
        };
        let top_bar = rect("top-bar");
        let pill = rect("world-transport");
        assert_eq!((pill.width.get(), pill.height.get()), (66.0, 24.0));
        let pill_cx = pill.x + pill.width.get() / 2.0;
        let bar_cx = top_bar.x + top_bar.width.get() / 2.0;
        assert!((pill_cx - bar_cx).abs() <= 1.0, "pill {pill_cx} vs top-bar {bar_cx}");
        assert!(pill.y >= top_bar.y && pill.y + pill.height.get() <= top_bar.y + top_bar.height.get());
        assert!(document.element_handle(&app.world, "game-transport-play").is_some());
        let halo = document.element_handle(&app.world, "viewport-play-halo").unwrap();
        assert!(acacia_ui_mount::presentation_hidden(&app.world, document, halo).unwrap());
        let mode = document.element_handle(&app.world, "status-mode").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, mode).unwrap(),
            "EDIT"
        );
    }
    assert_eq!(state(&app, entity, "world-transport-play"), (true, true, false));
    assert!(!state(&app, entity, "world-transport-stop").0);
    assert_eq!(state(&app, entity, "world-transport-pause"), (true, false, false));
    assert_eq!(state(&app, entity, "world-transport-step"), (true, false, false));

    app.world.resource_mut::<EditorWorkflow>().is_building = true;
    run_until_idle(&mut app);
    assert_eq!(state(&app, entity, "world-transport-play"), (true, false, false));
    app.world.resource_mut::<EditorWorkflow>().is_building = false;
    run_until_idle(&mut app);

    enter(&mut app, &thread, entity);
    run_until_idle(&mut app);
    assert!(!state(&app, entity, "world-transport-play").0);
    assert_eq!(state(&app, entity, "world-transport-stop"), (true, true, true));
    assert_eq!(state(&app, entity, "world-transport-pause"), (true, true, false));
    assert_eq!(state(&app, entity, "world-transport-step"), (true, false, false));
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let halo = document.element_handle(&app.world, "viewport-play-halo").unwrap();
        assert!(!acacia_ui_mount::presentation_hidden(&app.world, document, halo).unwrap());
        let mode = document.element_handle(&app.world, "status-mode").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, mode).unwrap(),
            "PLAY"
        );
    }

    press(&mut app, entity, "world-transport-pause");
    assert_eq!(play_state(&thread), PlaySessionState::Paused);
    assert_eq!(state(&app, entity, "world-transport-pause"), (true, true, true));
    assert_eq!(state(&app, entity, "world-transport-step"), (true, true, false));
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let mode = document.element_handle(&app.world, "status-mode").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, mode).unwrap(),
            "PAUSED"
        );
    }

    let before = steps.load(Ordering::SeqCst);
    press(&mut app, entity, "world-transport-step");
    assert_eq!(steps.load(Ordering::SeqCst), before + 1);
    assert_eq!(play_state(&thread), PlaySessionState::Paused);

    press(&mut app, entity, "world-transport-stop");
    assert_eq!(play_state(&thread), PlaySessionState::Stopped);
    assert_eq!(state(&app, entity, "world-transport-play"), (true, true, false));
    assert!(!state(&app, entity, "world-transport-stop").0);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let halo = document.element_handle(&app.world, "viewport-play-halo").unwrap();
        assert!(acacia_ui_mount::presentation_hidden(&app.world, document, halo).unwrap());
        let mode = document.element_handle(&app.world, "status-mode").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, mode).unwrap(),
            "EDIT"
        );
    }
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
        let store = app.world.resource::<UIDocumentStore>();
        store
            .get(entity)
            .unwrap()
            .element_handle(&app.world, "game-input")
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
    let store = app.world.resource::<UIDocumentStore>();
    let toasts = acacia_ui_mount::presentation_collection(
        store.get(entity).unwrap(),
        acacia_ui_api::UICollectionId::from_name("notifications"),
    )
    .unwrap_or_default();
    assert!(toasts.is_empty(), "no toast tells it");
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The cursor the window holds once the platform applied the commands the
/// shell queued, as its grab and whether it shows.
pub(super) fn held_cursor(app: &mut App) -> (acacia_core::CursorLockMode, bool) {
    let queued = std::mem::take(&mut app.world.resource_mut::<acacia_window::WindowCommands>().queue);
    let mut windows = app.world.resource_mut::<Windows>();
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
        lock: acacia_core::CursorLockMode::Locked,
        ..PlayCursor::FREE
    };
    let (_temp, mut app, thread, entity) = project(backend);
    let free = (acacia_core::CursorLockMode::None, true);
    let locked = (acacia_core::CursorLockMode::Locked, false);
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
    assert_eq!(held_cursor(&mut app), free, "a window without focus frees it");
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
