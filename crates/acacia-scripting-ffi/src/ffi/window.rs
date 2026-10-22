use acacia_app::{CursorLockMode, FullscreenMode};
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;
use acacia_window::{
    PointerCapabilities, WindowCommand, WindowCommands, WindowId, WindowState, Windows,
    PRIMARY_WINDOW_ID,
};

pub(super) const FFI_ERROR_BOOL: u8 = 255;
pub(super) const FFI_ERROR_ENUM: u8 = 255;

pub(super) fn ensure_window_resources(world: &mut World) {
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

pub(super) fn with_window_state_by_id<T, F: Fn(&WindowState) -> T>(id: u64, f: F) -> Option<T> {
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
            if let Some(state) = world.get_resource::<WindowState>() {
                Some(f(&state))
            } else {
                Some(f(&WindowState::default()))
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

pub(super) fn update_state_and_queue_by_id(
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
            if !matches!(operation, acacia_window::PointerOperation::Grab(_)) {
                if let Err(error) = capabilities.action(operation) {
                    set_last_error(&error.to_string());
                    return StatusCode::Unsupported;
                }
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
            world
                .resource_mut::<Windows>()
                .sync_primary_state(&primary_state);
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

pub(super) fn fullscreen_to_u8(mode: FullscreenMode) -> u8 {
    match mode {
        FullscreenMode::Windowed => 0,
        FullscreenMode::Borderless => 1,
        FullscreenMode::Exclusive => 2,
    }
}

pub(super) fn fullscreen_from_u8(mode: u8) -> Option<FullscreenMode> {
    match mode {
        0 => Some(FullscreenMode::Windowed),
        1 => Some(FullscreenMode::Borderless),
        2 => Some(FullscreenMode::Exclusive),
        _ => None,
    }
}

pub(super) fn cursor_lock_to_u8(mode: CursorLockMode) -> u8 {
    match mode {
        CursorLockMode::None => 0,
        CursorLockMode::Locked => 1,
        CursorLockMode::Confined => 2,
    }
}

pub(super) fn cursor_lock_from_u8(mode: u8) -> Option<CursorLockMode> {
    match mode {
        0 => Some(CursorLockMode::None),
        1 => Some(CursorLockMode::Locked),
        2 => Some(CursorLockMode::Confined),
        _ => None,
    }
}

pub(super) fn bool_from_u8(value: u8, name: &str) -> Result<bool, StatusCode> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => {
            set_last_error(&format!("{name} must be 0 or 1"));
            Err(StatusCode::InvalidArgument)
        }
    }
}

pub(super) unsafe fn read_string(ptr: *const u8, len: i32) -> Result<String, StatusCode> {
    if len < 0 || (ptr.is_null() && len > 0) {
        set_last_error("invalid string pointer");
        return Err(StatusCode::InvalidArgument);
    }
    if len == 0 {
        return Ok(String::new());
    }

    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    match std::str::from_utf8(bytes) {
        Ok(value) => Ok(value.to_string()),
        Err(_) => {
            set_last_error("invalid UTF-8 string");
            Err(StatusCode::InvalidArgument)
        }
    }
}

pub(super) unsafe fn write_string(value: &str, out_buf: *mut u8, buf_len: i32) -> i32 {
    if buf_len < 0 {
        return -(value.len() as i32);
    }

    let bytes = value.as_bytes();
    let len = bytes.len().min(i32::MAX as usize) as i32;
    if bytes.is_empty() {
        return 0;
    }
    if out_buf.is_null() || buf_len < len {
        return -len;
    }

    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
    }
    len
}

mod lifecycle;
pub use lifecycle::{
    acacia_window_create, acacia_window_exists, acacia_window_primary_id, acacia_windows_count,
    acacia_windows_get_ids, FfiWindowDescriptor,
};

mod properties;
pub use properties::{
    acacia_window_get_cursor_lock_mode_by_id, acacia_window_get_height_by_id,
    acacia_window_get_mode_by_id, acacia_window_get_presentation_wait_seconds_by_id,
    acacia_window_get_scale_factor_by_id, acacia_window_get_title_by_id,
    acacia_window_get_width_by_id, acacia_window_is_close_requested_by_id,
    acacia_window_is_cursor_visible_by_id, acacia_window_is_focused_by_id,
    acacia_window_is_minimized_by_id, acacia_window_is_resizable_by_id,
    acacia_window_is_resized_this_frame_by_id, acacia_window_is_text_input_enabled_by_id,
    acacia_window_is_vsync_enabled_by_id, acacia_window_request_close_by_id,
    acacia_window_set_cursor_lock_mode_by_id, acacia_window_set_cursor_visible_by_id,
    acacia_window_set_mode_by_id, acacia_window_set_resizable_by_id, acacia_window_set_size_by_id,
    acacia_window_set_text_input_enabled_by_id, acacia_window_set_title_by_id,
    acacia_window_set_vsync_by_id,
};

#[cfg(test)]
#[path = "../tests/ffi/window/mod.rs"]
mod tests;
