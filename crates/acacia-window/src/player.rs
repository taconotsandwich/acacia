//! The window a project's player settings describe: the one a player opens,
//! and the one a game reads where its host opens none for it.

use acacia_app::PlayerSettings;
use acacia_core::CursorLockMode;
use acacia_ecs::World;

use crate::{
    CursorIcon, PRIMARY_WINDOW_ID, PointerCapabilities, PointerOperation, WindowCommand, WindowDescriptor, WindowSize,
    WindowState, WindowTheme, Windows,
};

/// The window `settings` describe. They say nothing of its title or theme.
pub fn player_window_descriptor(settings: &PlayerSettings, title: String, theme: WindowTheme) -> WindowDescriptor {
    WindowDescriptor {
        title,
        size: WindowSize::new(settings.default_width, settings.default_height),
        resizable: settings.resizable,
        transparent: settings.transparent,
        decorations: settings.decorations,
        click_through: settings.click_through,
        fit_primary_monitor: settings.fit_primary_monitor,
        always_on_top: settings.always_on_top,
        mode: settings.fullscreen_mode,
        present_mode: settings.present_mode,
        cursor_visible: settings.default_cursor_visible,
        cursor_lock_mode: settings.default_cursor_lock_mode,
        theme,
    }
}

/// Make the game's window the one the world's [`PlayerSettings`] describe,
/// titled `project_name` unless that is empty. Every host calls it once the
/// project's settings are loaded, so a game reads the same window whether or
/// not one opens for it. A world without a window is left as it is.
pub fn apply_player_settings(world: &mut World, project_name: &str) {
    let settings = player_settings(world);
    let Some(mut state) = world.get_resource_mut::<WindowState>() else {
        return;
    };
    let title = if project_name.is_empty() {
        state.title.clone()
    } else {
        project_name.to_owned()
    };
    let descriptor = player_window_descriptor(&settings, title, state.theme);
    state.describe(&descriptor);
    let state = state.clone();
    if let Some(mut windows) = world.get_resource_mut::<Windows>() {
        windows.sync_primary_state(&state);
    }
    reset_player_cursor(world);
}

/// Give the game's window the cursor a player opens it with: the arrow, shown
/// and locked as the world's [`PlayerSettings`] say, as far as its pointer can.
pub fn reset_player_cursor(world: &mut World) {
    let settings = player_settings(world);
    let capabilities = world
        .get_resource::<PointerCapabilities>()
        .map(|capabilities| *capabilities)
        .unwrap_or_default();
    let id = PRIMARY_WINDOW_ID;
    let visible = settings.default_cursor_visible;
    let lock = settings.default_cursor_lock_mode;
    record_primary_pointer(
        world,
        &[
            WindowCommand::SetCursorIcon {
                id,
                icon: CursorIcon::Default,
            },
            WindowCommand::SetCursorVisible {
                id,
                visible: visible || capabilities.action(PointerOperation::Visibility(visible)).is_err(),
            },
            WindowCommand::SetCursorGrab {
                id,
                mode: match capabilities.action(PointerOperation::Grab(lock)) {
                    Ok(_) => lock,
                    Err(_) => CursorLockMode::None,
                },
            },
        ],
    );
}

/// Record pointer `commands` as the game's window applying them, and tell the
/// input API the cursor it then holds.
pub fn record_primary_pointer(world: &mut World, commands: &[WindowCommand]) {
    for command in commands {
        if let Some(state) = world
            .get_resource_mut::<Windows>()
            .as_deref_mut()
            .and_then(Windows::primary_mut)
        {
            state.record_pointer_command(command);
        }
        if let Some(mut state) = world.get_resource_mut::<WindowState>() {
            state.record_pointer_command(command);
        }
    }
    crate::report_input_cursor(world);
}

fn player_settings(world: &World) -> PlayerSettings {
    world
        .get_resource::<PlayerSettings>()
        .map(|settings| settings.clone())
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "tests/player/mod.rs"]
mod tests;
