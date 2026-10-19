//! The cursor the game asks its window for, as Play reports it to the editor.

use acacia_editor_play::{PlayCursor, PlayCursorLock, PlayInput};
use acacia_window::{WindowCommands, WindowState};

use super::*;

#[test]
fn the_cursor_is_the_one_the_game_asks_its_window_for() {
    let mut backend = RuntimePlayBackend::new();
    assert_eq!(
        backend.cursor(),
        PlayCursor::default(),
        "no game asks for a cursor"
    );
    backend.enter(&two_root_world(), Path::new(".")).unwrap();
    assert_eq!(
        backend.cursor(),
        PlayCursor::default(),
        "a game that asked for nothing has the free cursor"
    );

    {
        let world = &mut backend.session.as_mut().unwrap().app.world;
        let commands = world.resource_mut::<WindowCommands>();
        commands.set_cursor_grab(acacia_app::CursorLockMode::Locked);
        commands.set_cursor_visible(false);
    }
    backend.step(1).unwrap();

    assert_eq!(
        backend.cursor(),
        PlayCursor {
            visible: false,
            lock: PlayCursorLock::Locked,
        }
    );
    backend.exit().unwrap();
}

fn lock(backend: &mut RuntimePlayBackend) {
    let world = &mut backend.session.as_mut().unwrap().app.world;
    let commands = world.resource_mut::<WindowCommands>();
    commands.set_cursor_grab(acacia_app::CursorLockMode::Locked);
    commands.set_cursor_visible(false);
}

/// The editor frees the game's cursor as a platform frees it: the game's
/// window holds the free cursor, and the game reads it so until it asks for
/// another.
#[test]
fn a_cursor_the_editor_frees_reads_free_to_the_game() {
    let locked = PlayCursor {
        visible: false,
        lock: PlayCursorLock::Locked,
    };
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&two_root_world(), Path::new(".")).unwrap();
    lock(&mut backend);
    backend.step(1).unwrap();
    assert_eq!(backend.cursor(), locked);

    backend.send_input(PlayInput::FreeCursor).unwrap();
    assert_eq!(backend.cursor(), PlayCursor::default());
    {
        let world = &backend.session.as_ref().unwrap().app.world;
        let state = world.resource::<WindowState>();
        assert_eq!(
            (state.cursor_grab, state.cursor_visible),
            (acacia_app::CursorLockMode::None, true),
            "the game reads its window's cursor as free"
        );
    }
    backend.step(1).unwrap();
    assert_eq!(
        backend.cursor(),
        PlayCursor::default(),
        "and does not take it back by itself"
    );

    lock(&mut backend);
    backend.step(1).unwrap();
    assert_eq!(
        backend.cursor(),
        locked,
        "a game that locks it again has it"
    );
    backend.exit().unwrap();
}
