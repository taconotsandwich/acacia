//! The cursor a session's game asks its window for, which the Game View
//! holds for it.

use acacia_ecs::World;
use acacia_editor_play::{PlayCursor, PlayCursorLock};
use acacia_window::WindowState;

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
