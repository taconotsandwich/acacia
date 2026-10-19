//! What the Game View forwards to the game during Play. The keyboard and the
//! pointer reach the game only while the Game View has focus, which counts as
//! the focus of the game's own window in a built game.

use super::transport::{enter, project, Backend};
use super::*;
use acacia_editor::play::PlayInput;
use acacia_window::{WindowInputFrames, WindowWheel, WindowWheelPhase, WindowWheelUnit};
use std::sync::{Arc, Mutex};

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
        let backend = Backend::default();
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
