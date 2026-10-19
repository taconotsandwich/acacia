//! The cursor a session's game asks its window for, which the Game View
//! holds for it.

use acacia_ecs::World;
use acacia_editor_play::{PlayCursor, PlayCursorLock};
use acacia_window::{WindowCommand, WindowState, Windows, PRIMARY_WINDOW_ID};

/// The cursor the game's window holds, or the free cursor while it has no
/// window state.
pub(super) fn requested(world: &World) -> PlayCursor {
    world
        .get_resource::<WindowState>()
        .map_or_else(PlayCursor::default, |state| PlayCursor {
            visible: state.cursor_visible,
            lock: match state.cursor_grab {
                acacia_app::CursorLockMode::None => PlayCursorLock::None,
                acacia_app::CursorLockMode::Locked => PlayCursorLock::Locked,
                acacia_app::CursorLockMode::Confined => PlayCursorLock::Confined,
            },
        })
}

/// Free the cursor the game's window holds, as a platform frees it: the game
/// reads a free cursor that shows, through its window and through the input
/// API, until it asks for another.
pub(super) fn free(world: &mut World) {
    let commands = [
        WindowCommand::SetCursorGrab {
            id: PRIMARY_WINDOW_ID,
            mode: acacia_app::CursorLockMode::None,
        },
        WindowCommand::SetCursorVisible {
            id: PRIMARY_WINDOW_ID,
            visible: true,
        },
    ];
    for command in &commands {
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
