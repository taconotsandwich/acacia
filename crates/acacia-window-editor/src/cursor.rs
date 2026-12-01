//! The cursor a session's game asks its window for, which the Game View
//! holds for it.

use acacia_core::CursorLockMode;
use acacia_ecs::World;
use acacia_editor_play::PlayCursor;
use acacia_window::{CursorIcon, PRIMARY_WINDOW_ID, WindowCommand, WindowState, Windows};

/// The cursor the game's window holds, or the free cursor while it has no
/// window state.
pub(super) fn requested(world: &World) -> PlayCursor {
    world
        .get_resource::<WindowState>()
        .map_or_else(PlayCursor::default, |state| PlayCursor {
            visible: state.cursor_visible,
            lock: state.cursor_grab,
            // A hidden pointer is a cursor that does not show, which the
            // window state already says, so it reaches the editor as the arrow
            // it shows again as.
            icon: match state.cursor_icon {
                CursorIcon::Hidden => CursorIcon::Default,
                other => other,
            },
        })
}

/// Free the cursor the game's window holds, as a platform frees it: the game
/// reads a free cursor that shows, through its window and through the input
/// API, until it asks for another.
pub(super) fn free(world: &mut World) {
    record(
        world,
        &[
            WindowCommand::SetCursorGrab {
                id: PRIMARY_WINDOW_ID,
                mode: CursorLockMode::None,
            },
            WindowCommand::SetCursorVisible {
                id: PRIMARY_WINDOW_ID,
                visible: true,
            },
        ],
    );
}

/// Give the game's window the cursor a new window has: free, showing, and
/// in the arrow's shape. The game reads it so through its window and
/// through the input API, as a game that starts over does.
pub(super) fn reset(world: &mut World) {
    record(
        world,
        &[WindowCommand::SetCursorIcon {
            id: PRIMARY_WINDOW_ID,
            icon: CursorIcon::Default,
        }],
    );
    free(world);
}

/// Record `commands` as the game's window applying them, and tell the input
/// API the cursor it then holds.
fn record(world: &mut World, commands: &[WindowCommand]) {
    for command in commands {
        if let Some(state) = world
            .get_resource_mut::<Windows>()
            .and_then(|windows| windows.get_mut(PRIMARY_WINDOW_ID))
        {
            state.record_pointer_command(command);
        }
        if let Some(state) = world.get_resource_mut::<WindowState>() {
            state.record_pointer_command(command);
        }
    }
    acacia_window::report_input_cursor(world);
}
