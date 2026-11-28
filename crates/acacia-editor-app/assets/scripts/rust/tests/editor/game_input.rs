//! What the Game View forwards to the game during Play. The keyboard and the
//! pointer reach the game only while the Game View has focus, which counts as
//! the focus of the game's own window in a built game.

use super::transport::{Backend, enter, held_cursor, project};
use super::*;
use acacia_editor::play::{PlayCursor, PlayCursorIcon, PlayCursorLock, PlayInput};
use acacia_window::{
    WindowCursorIcon, WindowEvent, WindowEventKind, WindowInputFrames, WindowWheel,
    WindowWheelPhase, WindowWheelUnit,
};
use std::sync::{Arc, Mutex};

#[path = "game_input_scaled.rs"]
mod scaled;

#[path = "game_input_navigation.rs"]
mod navigation;

#[path = "game_input_text.rs"]
mod text;

/// Play running in a project, with its Game View shown and focused, as
/// entering Play leaves it.
struct Play {
    _temp: tempfile::TempDir,
    app: App,
    thread: SessionThread,
    entity: acacia_core::Entity,
    inputs: Arc<Mutex<Vec<PlayInput>>>,
}

impl Play {
    fn new() -> Self {
        Self::with(Backend::default())
    }

    fn with(backend: Backend) -> Self {
        let inputs = backend.inputs.clone();
        let (temp, mut app, thread, entity) = project(backend);
        enter(&mut app, &thread, entity);
        activity::show(&mut app, "game-view");
        inputs.lock().unwrap().clear();
        Self {
            _temp: temp,
            app,
            thread,
            entity,
            inputs,
        }
    }

    fn point(&self, id: &str) -> [f32; 2] {
        menus::point(&self.app, self.entity, id, None)
    }

    /// The input the game was sent since the last call.
    fn sent(&self) -> Vec<PlayInput> {
        std::mem::take(&mut *self.inputs.lock().unwrap())
    }

    /// Move the pointer to `at`, holding nothing.
    fn hover(&mut self, at: [f32; 2]) {
        pointer_frame(&mut self.app, at, false);
        run_until_idle(&mut self.app);
    }

    /// Turn the wheel `lines` lines with the pointer at `at`.
    fn wheel(&mut self, at: [f32; 2], lines: f32) {
        let frames = self.app.world.resource_mut::<WindowInputFrames>();
        frames.drive_pointer(PRIMARY_WINDOW_ID, at, &[]);
        frames.drive_wheel(
            PRIMARY_WINDOW_ID,
            WindowWheel {
                unit: WindowWheelUnit::Lines,
                phase: WindowWheelPhase::Moved,
                delta: [0.0, lines],
            },
        );
        run_until_idle(&mut self.app);
    }

    /// Move the mouse by `delta` as raw motion with its cursor at `at`, as the
    /// platform reports the movement of a cursor the window holds.
    fn motion(&mut self, at: [f32; 2], delta: [f32; 2]) {
        let frames = self.app.world.resource_mut::<WindowInputFrames>();
        frames.drive_pointer(PRIMARY_WINDOW_ID, at, &[]);
        frames.ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: WindowEventKind::MouseMotion {
                delta_x: delta[0],
                delta_y: delta[1],
            },
        });
        run_until_idle(&mut self.app);
    }

    /// Press and release keys in the editor's window, in order.
    fn keys(&mut self, edges: &[(&str, bool)]) {
        viewport::keys_in(&mut self.app, PRIMARY_WINDOW_ID, edges);
    }

    /// Run `change` on the session, then let the shell catch up.
    fn session<F>(&mut self, change: F)
    where
        F: FnOnce(&mut acacia_editor::session::EditorSession) -> Result<(), String>
            + Send
            + 'static,
    {
        self.thread.handle().with_session(change).unwrap().unwrap();
        run_until_idle(&mut self.app);
    }

    /// Run the game one frame, so the editor reads the cursor it asks for.
    fn step(&mut self) {
        self.session(|session| session.step_play_mode(1).map(|_| ()));
    }

    /// Whether `id` shows.
    fn shown(&self, id: &str) -> bool {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        acacia_ui_mount::presentation_visible(document, document.element_handle(id).unwrap())
            .unwrap()
    }

    /// Where `id` sits in the window, and its size.
    fn rect(&self, id: &str) -> [f32; 4] {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(
            &self.app.world,
            document,
            document.element_handle(id).unwrap(),
        )
        .unwrap();
        [rect.x, rect.y, rect.width.get(), rect.height.get()]
    }

    /// The shape the editor's window shows its pointer in.
    fn icon(&mut self) -> WindowCursorIcon {
        held_cursor(&mut self.app);
        self.app
            .world
            .resource::<Windows>()
            .get(PRIMARY_WINDOW_ID)
            .unwrap()
            .cursor_icon
    }

    fn finish(mut self) {
        self.app.shutdown().unwrap();
        self.thread.stop().unwrap();
    }
}

fn scrolls(sent: Vec<PlayInput>) -> Vec<PlayInput> {
    sent.into_iter()
        .filter(|input| matches!(input, PlayInput::Scroll { .. }))
        .collect()
}

#[test]
fn wheel_over_the_game_view_reaches_mouse_scroll() {
    let mut play = Play::new();
    let game = play.point("game-input");
    play.hover(game);
    play.sent();
    play.wheel(game, -1.0);
    assert_eq!(
        scrolls(play.sent()),
        [PlayInput::Scroll { x: 0.0, y: -1.0 }],
        "the wheel reaches the game once, as the platform reported it"
    );

    let status = play.point("status");
    click_at(&mut play.app, status);
    play.hover(game);
    play.sent();
    play.wheel(game, -1.0);
    assert!(
        scrolls(play.sent()).is_empty(),
        "a Game View without focus keeps the wheel from the game"
    );
    play.finish();
}

fn pointers(sent: Vec<PlayInput>) -> Vec<PlayInput> {
    sent.into_iter()
        .filter(|input| matches!(input, PlayInput::Pointer { .. }))
        .collect()
}

#[test]
fn hover_does_not_reach_the_child_while_unfocused() {
    let mut play = Play::new();
    let game = play.point("game-input");
    let status = play.point("status");
    click_at(&mut play.app, status);
    play.sent();
    play.hover(game);
    play.hover([game[0] + 10.0, game[1] + 10.0]);
    assert!(
        pointers(play.sent()).is_empty(),
        "a Game View without focus keeps the pointer from the game"
    );

    click_at(&mut play.app, game);
    let sent = pointers(play.sent());
    assert!(
        sent.iter().any(|input| matches!(
            input,
            PlayInput::Pointer { buttons, .. } if buttons == &["LeftButton"]
        )),
        "the press that focuses the Game View reaches the game: {sent:?}"
    );
    play.hover([game[0] + 10.0, game[1] + 10.0]);
    assert!(
        !pointers(play.sent()).is_empty(),
        "and the pointer over it reaches the game from then on"
    );
    play.finish();
}

/// A paused game gives the editor its cursor back, whatever the game asked
/// for, and the game has it again once Play resumes.
#[test]
fn pausing_play_releases_and_resuming_restores_the_cursor() {
    let backend = Backend::default();
    *backend.cursor.lock().unwrap() = PlayCursor {
        visible: false,
        lock: PlayCursorLock::Locked,
        ..PlayCursor::FREE
    };
    let mut play = Play::with(backend);
    let free = (acacia_app::CursorLockMode::None, true);
    let locked = (acacia_app::CursorLockMode::Locked, false);
    play.hover(play.point("game-input"));
    play.session(|session| session.step_play_mode(1).map(|_| ()));
    assert_eq!(
        held_cursor(&mut play.app),
        locked,
        "the running game holds its cursor"
    );

    play.session(|session| session.pause_play_mode().map(|_| ()));
    assert_eq!(
        held_cursor(&mut play.app),
        free,
        "a paused game frees the cursor"
    );

    play.session(|session| session.resume_play_mode().map(|_| ()));
    assert_eq!(
        held_cursor(&mut play.app),
        locked,
        "resuming gives the game its cursor back"
    );
    play.finish();
}

/// Plain Escape reaches the game, as a built game reads it. Shift+Escape
/// stays with the editor: it frees the cursor the game holds and tells the
/// game, which reads its cursor as free, so a game that locks it again on a
/// click works as in a build.
#[test]
fn plain_escape_reaches_the_game_and_shift_escape_frees_the_cursor() {
    let locked_cursor = PlayCursor {
        visible: false,
        lock: PlayCursorLock::Locked,
        ..PlayCursor::FREE
    };
    let backend = Backend::default();
    let cursor = Arc::clone(&backend.cursor);
    *cursor.lock().unwrap() = locked_cursor;
    let mut play = Play::with(backend);
    let free = (acacia_app::CursorLockMode::None, true);
    let locked = (acacia_app::CursorLockMode::Locked, false);
    play.hover(play.point("game-input"));
    let step =
        |session: &mut acacia_editor::session::EditorSession| session.step_play_mode(1).map(|_| ());
    play.session(step);
    assert_eq!(held_cursor(&mut play.app), locked);
    play.sent();

    play.keys(&[("Escape", true)]);
    play.keys(&[("Escape", false)]);
    let sent = play.sent();
    assert!(
        sent.contains(&PlayInput::Keys(vec!["Escape".to_owned()])),
        "plain Escape reaches the game: {sent:?}"
    );
    assert!(!sent.contains(&PlayInput::FreeCursor), "{sent:?}");
    assert_eq!(
        held_cursor(&mut play.app),
        locked,
        "and leaves the game its cursor"
    );

    play.keys(&[("ShiftLeft", true)]);
    play.sent();
    play.keys(&[("Escape", true)]);
    let sent = play.sent();
    assert!(
        !sent.iter().any(|input| matches!(
            input,
            PlayInput::Keys(keys) if keys.iter().any(|key| key == "Escape")
        )),
        "Shift+Escape stays with the editor: {sent:?}"
    );
    assert!(
        sent.contains(&PlayInput::FreeCursor),
        "and tells the game its cursor is free: {sent:?}"
    );
    assert_eq!(held_cursor(&mut play.app), free, "Shift+Escape frees it");
    play.keys(&[("Escape", false), ("ShiftLeft", false)]);
    play.session(step);
    assert_eq!(
        held_cursor(&mut play.app),
        free,
        "the game reads its cursor as free and does not take it back"
    );

    *cursor.lock().unwrap() = locked_cursor;
    play.session(step);
    assert_eq!(
        held_cursor(&mut play.app),
        locked,
        "a game that locks it again has it"
    );
    play.finish();
}

/// A game that locked its cursor and hid it.
const LOCKED: PlayCursor = PlayCursor {
    visible: false,
    lock: PlayCursorLock::Locked,
    ..PlayCursor::FREE
};

#[test]
fn a_hidden_game_cursor_leaves_editor_chrome_visible() {
    let backend = Backend::default();
    let cursor = Arc::clone(&backend.cursor);
    *cursor.lock().unwrap() = LOCKED;
    let mut play = Play::with(backend);
    play.step();
    let game = play.point("game-input");
    let status = play.point("status");
    play.hover(game);
    assert!(!held_cursor(&mut play.app).1);

    play.hover(status);
    assert_eq!(play.icon(), WindowCursorIcon::Default);
    assert!(
        held_cursor(&mut play.app).1,
        "the editor pointer shows outside the frame while the game holds it"
    );
    assert!(play.shown("game-cursor-hint"));

    play.hover(game);
    assert!(
        !held_cursor(&mut play.app).1,
        "returning to the frame hides it"
    );
    *cursor.lock().unwrap() = PlayCursor::FREE;
    play.step();
    assert!(
        held_cursor(&mut play.app).1,
        "a game that frees it leaves it visible"
    );
    *cursor.lock().unwrap() = LOCKED;
    play.step();
    assert!(!held_cursor(&mut play.app).1);
    play.session(|session| session.pause_play_mode().map(|_| ()));
    assert!(
        held_cursor(&mut play.app).1,
        "pausing frees the hidden pointer"
    );
    play.finish();
}

#[test]
fn dragging_out_of_the_game_view_restores_a_hidden_cursor() {
    let backend = Backend::default();
    *backend.cursor.lock().unwrap() = PlayCursor {
        visible: false,
        ..PlayCursor::FREE
    };
    let mut play = Play::with(backend);
    play.step();
    let game = play.point("game-input");
    let status = play.point("status");
    play.hover(game);
    assert!(!held_cursor(&mut play.app).1);
    pointer_frame(&mut play.app, game, true);
    pointer_frame(&mut play.app, status, true);
    run_until_idle(&mut play.app);
    assert!(
        held_cursor(&mut play.app).1,
        "capturing the pointer must not hide it over editor chrome"
    );
    pointer_frame(&mut play.app, status, false);
    run_until_idle(&mut play.app);
    play.hover(game);
    assert!(!held_cursor(&mut play.app).1);
    play.finish();
}

/// The toolbar tells how to free the cursor only while the game holds it,
/// never while the game leaves it free, while the Game View has lost the
/// keyboard, or once Shift+Escape freed it.
#[test]
fn release_hint_shows_only_while_the_game_holds_the_cursor() {
    let backend = Backend::default();
    let cursor = Arc::clone(&backend.cursor);
    let mut play = Play::with(backend);
    play.step();
    assert!(
        !play.shown("game-cursor-hint"),
        "a game that leaves the cursor free shows no hint"
    );

    *cursor.lock().unwrap() = LOCKED;
    play.step();
    assert!(
        play.shown("game-cursor-hint"),
        "a game that holds the cursor shows the hint"
    );

    let status = play.point("status");
    click_at(&mut play.app, status);
    assert!(
        !play.shown("game-cursor-hint"),
        "a Game View without the keyboard holds no cursor to free"
    );
    let game = play.point("game-input");
    click_at(&mut play.app, game);
    assert!(
        play.shown("game-cursor-hint"),
        "the hint shows again once the Game View has the keyboard"
    );

    play.keys(&[("ShiftLeft", true)]);
    play.keys(&[("Escape", true)]);
    assert!(
        !play.shown("game-cursor-hint"),
        "Shift+Escape frees the cursor and hides the hint"
    );
    play.keys(&[("Escape", false), ("ShiftLeft", false)]);
    play.finish();
}

/// The hint shows in the toolbar, beside the game's image rather than over
/// it. A Game View capture reads the frame the game draws at the size of the
/// Game View's frame, and that frame keeps its place and size, and the game
/// the viewport it draws at, while the hint shows.
#[test]
fn game_view_capture_is_unchanged_while_the_hint_shows() {
    let backend = Backend::default();
    let cursor = Arc::clone(&backend.cursor);
    let mut play = Play::with(backend);
    let viewport = |play: &Play| {
        play.thread
            .handle()
            .with_session(|session| session.play_viewport())
            .unwrap()
    };
    play.step();
    assert!(!play.shown("game-cursor-hint"));
    let frame = play.rect("game-input");
    let image = play.rect("game-surface");
    let drawn = viewport(&play);

    *cursor.lock().unwrap() = LOCKED;
    play.step();
    assert!(play.shown("game-cursor-hint"));
    assert_eq!(
        play.rect("game-input"),
        frame,
        "the frame keeps its place and size"
    );
    assert_eq!(play.rect("game-surface"), image, "and so does the image");
    assert_eq!(viewport(&play), drawn, "the game draws as it did");
    let hint = play.rect("game-cursor-hint");
    assert!(
        hint[1] + hint[3] <= frame[1],
        "the hint sits above the frame, in the toolbar: {hint:?} over {frame:?}"
    );
    play.finish();
}

/// The pointer takes the shape the game asks for over the Game View's frame
/// while the Game View has the keyboard and the game runs, as it does over a
/// built game's window, and the editor's own shapes elsewhere.
#[test]
fn the_games_cursor_icon_shows_over_the_focused_game_view() {
    let backend = Backend::default();
    *backend.cursor.lock().unwrap() = PlayCursor {
        icon: PlayCursorIcon::Crosshair,
        ..PlayCursor::FREE
    };
    let mut play = Play::with(backend);
    play.step();
    let game = play.point("game-input");
    let status = play.point("status");
    play.hover(game);
    assert_eq!(
        play.icon(),
        WindowCursorIcon::Crosshair,
        "the game's shape shows over its frame"
    );
    assert!(
        !play.shown("game-cursor-hint"),
        "a shape alone holds no cursor to free"
    );
    play.hover(status);
    assert_eq!(
        play.icon(),
        WindowCursorIcon::Default,
        "the editor's own shape shows elsewhere"
    );

    click_at(&mut play.app, status);
    play.hover(game);
    assert_eq!(
        play.icon(),
        WindowCursorIcon::Default,
        "a Game View without the keyboard shows the editor's arrow"
    );
    click_at(&mut play.app, game);
    assert_eq!(
        play.icon(),
        WindowCursorIcon::Crosshair,
        "the game's shape shows once the Game View has the keyboard"
    );

    play.session(|session| session.pause_play_mode().map(|_| ()));
    assert_eq!(
        play.icon(),
        WindowCursorIcon::Default,
        "a paused game gives the editor its arrow back"
    );
    play.finish();
}

fn motions(sent: Vec<PlayInput>) -> Vec<PlayInput> {
    sent.into_iter()
        .filter(|input| matches!(input, PlayInput::MouseMotion { .. }))
        .collect()
}

/// While the game holds the cursor, the mouse's raw motion reaches the game,
/// which reads it as a built game reads a locked cursor's movement. A free
/// cursor moves the game by its positions, and a Game View without the
/// keyboard sends nothing.
#[test]
fn raw_motion_reaches_the_game_while_it_holds_the_cursor() {
    let backend = Backend::default();
    let cursor = Arc::clone(&backend.cursor);
    *cursor.lock().unwrap() = LOCKED;
    let mut play = Play::with(backend);
    play.step();
    let game = play.point("game-input");
    play.hover(game);
    play.sent();
    play.motion(game, [3.0, -2.0]);
    assert_eq!(
        motions(play.sent()),
        [PlayInput::MouseMotion { x: 3.0, y: -2.0 }],
        "the motion reaches the game once, as the platform reported it"
    );

    *cursor.lock().unwrap() = PlayCursor::FREE;
    play.step();
    play.sent();
    play.motion(game, [3.0, -2.0]);
    assert!(
        motions(play.sent()).is_empty(),
        "a free cursor sends no motion"
    );

    *cursor.lock().unwrap() = LOCKED;
    play.step();
    let status = play.point("status");
    click_at(&mut play.app, status);
    play.sent();
    play.motion(game, [3.0, -2.0]);
    assert!(
        motions(play.sent()).is_empty(),
        "a Game View without the keyboard keeps the motion from the game"
    );
    play.finish();
}
