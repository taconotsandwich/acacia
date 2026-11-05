//! The cursor a session's game asks its window for, which the Game View
//! holds for it.

use acacia_ecs::World;
use acacia_editor_play::{PlayCursor, PlayCursorIcon, PlayCursorLock};
use acacia_window::{PRIMARY_WINDOW_ID, WindowCommand, WindowCursorIcon, WindowState, Windows};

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
            icon: icon(state.cursor_icon),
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
                mode: acacia_app::CursorLockMode::None,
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
            icon: WindowCursorIcon::Default,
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

/// The shape `icon` names. A hidden pointer is a cursor that does not show,
/// which the window state already says, so it reaches the editor as the
/// arrow it shows again as.
fn icon(icon: WindowCursorIcon) -> PlayCursorIcon {
    match icon {
        WindowCursorIcon::Default | WindowCursorIcon::Hidden => PlayCursorIcon::Default,
        WindowCursorIcon::Pointer => PlayCursorIcon::Pointer,
        WindowCursorIcon::Text => PlayCursorIcon::Text,
        WindowCursorIcon::Crosshair => PlayCursorIcon::Crosshair,
        WindowCursorIcon::Move => PlayCursorIcon::Move,
        WindowCursorIcon::Grab => PlayCursorIcon::Grab,
        WindowCursorIcon::Grabbing => PlayCursorIcon::Grabbing,
        WindowCursorIcon::NotAllowed => PlayCursorIcon::NotAllowed,
        WindowCursorIcon::Wait => PlayCursorIcon::Wait,
        WindowCursorIcon::Progress => PlayCursorIcon::Progress,
        WindowCursorIcon::Help => PlayCursorIcon::Help,
        WindowCursorIcon::EwResize => PlayCursorIcon::EwResize,
        WindowCursorIcon::NsResize => PlayCursorIcon::NsResize,
        WindowCursorIcon::NeswResize => PlayCursorIcon::NeswResize,
        WindowCursorIcon::NwseResize => PlayCursorIcon::NwseResize,
        WindowCursorIcon::ColResize => PlayCursorIcon::ColResize,
        WindowCursorIcon::RowResize => PlayCursorIcon::RowResize,
    }
}
