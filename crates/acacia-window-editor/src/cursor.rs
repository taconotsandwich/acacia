//! The cursor a session's game asks its window for, which the Game View
//! holds for it.

use acacia_core::CursorLockMode;
use acacia_ecs::World;
use acacia_editor_play::PlayCursor;
use acacia_window::{CursorIcon, PRIMARY_WINDOW_ID, WindowCommand, WindowState};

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
    acacia_window::engine::record_primary_pointer(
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
