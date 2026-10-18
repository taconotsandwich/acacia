//! The cursor the game asks its window for, as Play reports it to the editor.

use acacia_editor_play::{PlayCursor, PlayCursorLock};
use acacia_window::WindowCommands;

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
