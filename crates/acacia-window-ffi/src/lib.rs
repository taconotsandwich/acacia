use acacia_app::{PresentMode, WindowMode};
use acacia_core::CursorLockMode;
use acacia_ecs::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world as with_world_mut};
use acacia_window::{
    PRIMARY_WINDOW_ID, PointerCapabilities, WindowCommand, WindowCommands, WindowId, WindowState, WindowTheme, Windows,
};

pub const FFI_ERROR_BOOL: u8 = 255;
pub const FFI_ERROR_ENUM: u8 = 255;

pub fn ensure_window_resources(world: &mut World) {
    if world.get_resource::<WindowState>().is_none() {
        world.insert_resource(WindowState::default());
    }
    if world.get_resource::<Windows>().is_none() {
        let primary = world
            .get_resource::<WindowState>()
            .map(|state| state.clone())
            .unwrap_or_default();
        world.insert_resource(Windows::from_primary(primary));
    }
}

pub fn with_window_state_by_id<T, F: Fn(&WindowState) -> T>(id: u64, f: F) -> Option<T> {
    read_world(|world| {
        let id = WindowId(id);
        if let Some(windows) = world.get_resource::<Windows>() {
            if let Some(state) = windows.get(id) {
                return Some(f(state));
            }
            if id == windows.primary {
                if let Some(state) = world.get_resource::<WindowState>() {
                    return Some(f(&state));
                }
                return Some(f(&WindowState::default()));
            }
            return None;
        }
        if id == PRIMARY_WINDOW_ID {
            match world.get_resource::<WindowState>() {
                Some(state) => Some(f(&state)),
                _ => Some(f(&WindowState::default())),
            }
        } else {
            None
        }
    })
    .flatten()
    .or_else(|| {
        set_last_error("window id not found or no world pointer set");
        None
    })
}

pub fn update_state_and_queue_by_id(
    id: u64,
    mut update: impl FnMut(&mut WindowState),
    command: WindowCommand,
) -> StatusCode {
    with_world_mut(|world| {
        ensure_window_resources(world);
        let id = WindowId(id);
        let primary = world.resource::<Windows>().primary;
        if !world.resource::<Windows>().contains(id) {
            set_last_error("window id not found");
            return StatusCode::InvalidHandle;
        }

        if let Some(operation) = command.pointer_operation() {
            let capabilities = world
                .get_resource::<PointerCapabilities>()
                .map(|value| *value)
                .unwrap_or_default();
            if !matches!(operation, acacia_window::PointerOperation::Grab(_))
                && let Err(error) = capabilities.action(operation)
            {
                set_last_error(&error.to_string());
                return StatusCode::Unsupported;
            }
        }

        {
            let windows = world.resource_mut::<Windows>();
            if let Some(state) = windows.get_mut(id) {
                update(state);
            }
        }

        if id == primary {
            update(world.resource_mut::<WindowState>());
            let primary_state = world.resource::<WindowState>().clone();
            world.resource_mut::<Windows>().sync_primary_state(&primary_state);
        }

        if world.get_resource::<WindowCommands>().is_none() {
            world.insert_resource(WindowCommands::default());
        }
        world.resource_mut::<WindowCommands>().queue.push(command);
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

pub fn window_mode_to_u8(mode: WindowMode) -> u8 {
    match mode {
        WindowMode::Windowed => 0,
        WindowMode::Borderless => 1,
        WindowMode::Exclusive => 2,
    }
}

pub fn window_mode_from_u8(mode: u8) -> Option<WindowMode> {
    match mode {
        0 => Some(WindowMode::Windowed),
        1 => Some(WindowMode::Borderless),
        2 => Some(WindowMode::Exclusive),
        _ => None,
    }
}

pub fn window_theme_to_u8(theme: WindowTheme) -> u8 {
    match theme {
        WindowTheme::System => 0,
        WindowTheme::Light => 1,
        WindowTheme::Dark => 2,
    }
}

pub fn window_theme_from_u8(theme: u8) -> Option<WindowTheme> {
    match theme {
        0 => Some(WindowTheme::System),
        1 => Some(WindowTheme::Light),
        2 => Some(WindowTheme::Dark),
        _ => None,
    }
}

pub fn present_mode_to_u8(mode: PresentMode) -> u8 {
    acacia_app::engine::present_mode_as_u8(mode)
}

pub fn present_mode_from_u8(mode: u8) -> Option<PresentMode> {
    acacia_app::engine::present_mode_from_u8(mode)
}

pub fn cursor_lock_to_u8(mode: CursorLockMode) -> u8 {
    acacia_core::engine::cursor_lock_mode_as_u8(mode)
}

pub fn cursor_lock_from_u8(mode: u8) -> Option<CursorLockMode> {
    acacia_core::engine::cursor_lock_mode_try_from_u8(mode)
}

pub fn bool_from_u8(value: u8, name: &str) -> Result<bool, StatusCode> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => {
            set_last_error(&format!("{name} must be 0 or 1"));
            Err(StatusCode::InvalidArgument)
        }
    }
}

#[path = "window/lifecycle.rs"]
mod lifecycle;
pub use lifecycle::{
    acacia_window_count, acacia_window_create, acacia_window_exists, acacia_window_get_ids, acacia_window_primary_id,
};

#[path = "window/properties.rs"]
mod properties;
pub use properties::{
    acacia_window_get_cursor_lock_mode_by_id, acacia_window_get_height_by_id, acacia_window_get_mode_by_id,
    acacia_window_get_present_mode_by_id, acacia_window_get_presentation_wait_seconds_by_id,
    acacia_window_get_scale_factor_by_id, acacia_window_get_theme_by_id, acacia_window_get_title_by_id,
    acacia_window_get_width_by_id, acacia_window_is_close_requested_by_id, acacia_window_is_cursor_visible_by_id,
    acacia_window_is_focused_by_id, acacia_window_is_minimized_by_id, acacia_window_is_resizable_by_id,
    acacia_window_is_resized_this_frame_by_id, acacia_window_request_close_by_id,
    acacia_window_set_cursor_lock_mode_by_id, acacia_window_set_cursor_visible_by_id, acacia_window_set_mode_by_id,
    acacia_window_set_present_mode_by_id, acacia_window_set_resizable_by_id, acacia_window_set_size_by_id,
    acacia_window_set_theme_by_id, acacia_window_set_title_by_id,
};

#[cfg(test)]
#[path = "tests/window/mod.rs"]
mod tests;

pub fn register() {
    retain_domain_ffi_exports();
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-window-ffi",
    exports: [
        acacia_window_count,
        acacia_window_create,
        acacia_window_exists,
        acacia_window_get_cursor_lock_mode_by_id,
        acacia_window_get_height_by_id,
        acacia_window_get_ids,
        acacia_window_get_mode_by_id,
        acacia_window_get_present_mode_by_id,
        acacia_window_get_presentation_wait_seconds_by_id,
        acacia_window_get_scale_factor_by_id,
        acacia_window_get_theme_by_id,
        acacia_window_get_title_by_id,
        acacia_window_get_width_by_id,
        acacia_window_is_close_requested_by_id,
        acacia_window_is_cursor_visible_by_id,
        acacia_window_is_focused_by_id,
        acacia_window_is_minimized_by_id,
        acacia_window_is_resizable_by_id,
        acacia_window_is_resized_this_frame_by_id,
        acacia_window_primary_id,
        acacia_window_request_close_by_id,
        acacia_window_set_cursor_lock_mode_by_id,
        acacia_window_set_cursor_visible_by_id,
        acacia_window_set_mode_by_id,
        acacia_window_set_present_mode_by_id,
        acacia_window_set_resizable_by_id,
        acacia_window_set_size_by_id,
        acacia_window_set_theme_by_id,
        acacia_window_set_title_by_id,
    ],
}

pub mod ffi_types {
    include!("ffi_types_window.rs");
}
