use std::cell::Cell;

use acacia_app::{PresentMode, WindowMode};
use acacia_core::CursorLockMode;
use acacia_ecs::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world as with_world_mut};
use acacia_window::engine::{
    check_window_command_values, read_dropped_files, read_window_state, window_error_code, write_window,
};
use acacia_window::{WindowCommand, WindowCommands, WindowError, WindowInputFrames, WindowState, WindowTheme, Windows};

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
    if world.get_resource::<WindowCommands>().is_none() {
        world.insert_resource(WindowCommands::default());
    }
}

/// Read window `id` as the engine reads it for a script, through
/// `acacia_window::engine::read_window_state`.
pub fn with_window_state_by_id<T, F: Fn(&WindowState) -> T>(id: u64, f: F) -> Option<T> {
    read_world(|world| {
        read_window_state(
            world.get_resource::<Windows>().as_deref(),
            world.get_resource::<WindowState>().as_deref(),
            acacia_core::engine::window_id_from_raw(id),
            f,
        )
    })
    .flatten()
    .or_else(|| {
        set_last_error("window id not found or no world pointer set");
        None
    })
}

/// Read the files and folders dropped on window `id` this frame, through
/// `acacia_window::engine::read_dropped_files`.
pub fn with_dropped_files_by_id<T, F: FnOnce(&[String]) -> T>(id: u64, f: F) -> Option<T> {
    read_world(|world| {
        read_dropped_files(
            world.get_resource::<Windows>().as_deref(),
            world.get_resource::<WindowState>().as_deref(),
            world.get_resource::<WindowInputFrames>().as_deref(),
            acacia_core::engine::window_id_from_raw(id),
        )
        .map(f)
    })
    .flatten()
    .or_else(|| {
        set_last_error("window id not found or no world pointer set");
        None
    })
}

/// Write `command` through `acacia_window::engine::write_window`, after
/// giving the world the window resources it lacks.
pub fn write_window_command(command: WindowCommand) -> StatusCode {
    // A value is judged before the world is, so a bad one is refused even
    // with no world bound.
    if let Err(error) = check_window_command_values(&command) {
        return window_error_status(&error);
    }
    with_world_mut(|world| {
        ensure_window_resources(world);
        match write_window(world, command) {
            Ok(()) => StatusCode::Ok,
            Err(error) => window_error_status(&error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// What [`acacia_window_last_error`] answers when no `WindowError` is kept.
const NO_ERROR: u8 = u8::MAX;

thread_local! {
    /// The `WindowError` the last refused window call on this thread failed
    /// with, by its number, until it is read.
    static REFUSED: Cell<u8> = const { Cell::new(NO_ERROR) };
}

/// Take the number of the `WindowError` a window call on this thread failed
/// with, and forget it. 255 when there is none, as after a call that failed
/// for another reason.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| NO_ERROR, || REFUSED.replace(NO_ERROR))
}

/// Keep `error` for [`acacia_window_last_error`] and its message as the last
/// error, and return its status.
pub fn window_error_status(error: &WindowError) -> StatusCode {
    REFUSED.set(window_error_code(error));
    set_last_error(&error.to_string());
    match error {
        WindowError::UnknownWindow(_) => StatusCode::InvalidHandle,
        WindowError::EmptyTitle
        | WindowError::EmptySize
        | WindowError::UnknownMonitor(_)
        | WindowError::UnsupportedVideoMode(_)
        | WindowError::InvalidFileDialogFilter(_)
        | WindowError::InvalidFileDialogPath
        | WindowError::UnsupportedWindowIcon(_)
        | WindowError::NonFiniteHotspot
        | WindowError::NoCpuPixels(_)
        | WindowError::EmptyOrientations => StatusCode::InvalidArgument,
        WindowError::UnsupportedPointer(_)
        | WindowError::UnknownMonitorPosition(_)
        | WindowError::UnsupportedExclusiveFullscreen
        | WindowError::UnsupportedSoftwareCursor
        | WindowError::FileDialogUnavailable
        | WindowError::RenderingUnavailable => StatusCode::Unsupported,
        WindowError::ClipboardUnavailable | WindowError::ClipboardFocusLost | WindowError::FileDialogBusy => {
            StatusCode::NotReady
        }
        _ => StatusCode::InternalError,
    }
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

#[path = "window/clipboard.rs"]
mod clipboard;
pub use clipboard::{
    acacia_window_clipboard_async_dispose, acacia_window_clipboard_async_is_complete,
    acacia_window_clipboard_async_take, acacia_window_read_clipboard_text_async_by_id,
    acacia_window_write_clipboard_text_async_by_id,
};

#[path = "window/file_dialog.rs"]
mod file_dialog;
pub use file_dialog::{
    acacia_window_file_dialog_async_dispose, acacia_window_file_dialog_async_is_complete,
    acacia_window_file_dialog_async_take, acacia_window_open_file_dialog_async_by_id,
    acacia_window_save_file_dialog_async_by_id,
};

#[path = "window/lifecycle.rs"]
mod lifecycle;
pub use lifecycle::{
    acacia_window_count, acacia_window_create, acacia_window_exists, acacia_window_get_ids, acacia_window_primary_id,
};

#[path = "window/properties.rs"]
mod properties;
pub use properties::{
    acacia_window_get_cursor_lock_mode_by_id, acacia_window_get_dropped_file_by_id,
    acacia_window_get_dropped_file_count_by_id, acacia_window_get_height_by_id,
    acacia_window_get_keep_screen_awake_by_id, acacia_window_get_min_size_by_id, acacia_window_get_mode_by_id,
    acacia_window_get_position_by_id, acacia_window_get_present_mode_by_id,
    acacia_window_get_presentation_wait_seconds_by_id, acacia_window_get_scale_factor_by_id,
    acacia_window_get_theme_by_id, acacia_window_get_title_by_id, acacia_window_get_width_by_id,
    acacia_window_is_close_requested_by_id, acacia_window_is_cursor_visible_by_id, acacia_window_is_focused_by_id,
    acacia_window_is_maximized_by_id, acacia_window_is_minimized_by_id, acacia_window_is_resizable_by_id,
    acacia_window_is_resized_this_frame_by_id, acacia_window_request_attention_by_id,
    acacia_window_request_close_by_id, acacia_window_set_cursor_lock_mode_by_id,
    acacia_window_set_cursor_visible_by_id, acacia_window_set_icon_by_id, acacia_window_set_keep_screen_awake_by_id,
    acacia_window_set_maximized_by_id, acacia_window_set_min_size_by_id, acacia_window_set_mode_by_id,
    acacia_window_set_position_by_id, acacia_window_set_present_mode_by_id, acacia_window_set_resizable_by_id,
    acacia_window_set_size_by_id, acacia_window_set_theme_by_id, acacia_window_set_title_by_id,
};

#[path = "window/monitors.rs"]
mod monitors;
pub use monitors::{
    acacia_window_get_monitor_by_id, acacia_window_get_video_mode_by_id, acacia_window_monitors_count,
    acacia_window_monitors_get, acacia_window_monitors_get_generation, acacia_window_monitors_get_name,
    acacia_window_monitors_get_video_mode, acacia_window_set_monitor_by_id, acacia_window_set_video_mode_by_id,
};

#[path = "window/screen.rs"]
mod screen;
pub use screen::{
    acacia_window_get_allowed_orientations_by_id, acacia_window_get_display_cutouts_by_id,
    acacia_window_get_orientation_by_id, acacia_window_get_safe_area_by_id,
    acacia_window_set_allowed_orientations_by_id,
};

#[cfg(feature = "test-fixtures")]
mod test_fixtures;
#[cfg(feature = "test-fixtures")]
pub use test_fixtures::{
    acacia_test_window_backend_answer_file_dialog, acacia_test_window_backend_disable_icon_resolver,
    acacia_test_window_backend_enable_file_dialogs, acacia_test_window_backend_install,
    acacia_test_window_backend_report_screen, acacia_test_window_backend_serve_allowed_orientations,
    acacia_test_window_backend_serve_clipboard, acacia_test_window_backend_serve_keep_screen_awake,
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
        acacia_window_clipboard_async_dispose,
        acacia_window_clipboard_async_is_complete,
        acacia_window_clipboard_async_take,
        acacia_window_count,
        acacia_window_create,
        acacia_window_exists,
        acacia_window_file_dialog_async_dispose,
        acacia_window_file_dialog_async_is_complete,
        acacia_window_file_dialog_async_take,
        acacia_window_get_allowed_orientations_by_id,
        acacia_window_get_cursor_lock_mode_by_id,
        acacia_window_get_display_cutouts_by_id,
        acacia_window_get_dropped_file_by_id,
        acacia_window_get_dropped_file_count_by_id,
        acacia_window_get_height_by_id,
        acacia_window_get_ids,
        acacia_window_get_keep_screen_awake_by_id,
        acacia_window_get_min_size_by_id,
        acacia_window_get_mode_by_id,
        acacia_window_get_monitor_by_id,
        acacia_window_get_orientation_by_id,
        acacia_window_get_position_by_id,
        acacia_window_get_present_mode_by_id,
        acacia_window_get_presentation_wait_seconds_by_id,
        acacia_window_get_safe_area_by_id,
        acacia_window_get_scale_factor_by_id,
        acacia_window_get_theme_by_id,
        acacia_window_get_title_by_id,
        acacia_window_get_video_mode_by_id,
        acacia_window_get_width_by_id,
        acacia_window_is_close_requested_by_id,
        acacia_window_is_cursor_visible_by_id,
        acacia_window_is_focused_by_id,
        acacia_window_is_maximized_by_id,
        acacia_window_is_minimized_by_id,
        acacia_window_is_resizable_by_id,
        acacia_window_is_resized_this_frame_by_id,
        acacia_window_last_error,
        acacia_window_monitors_count,
        acacia_window_monitors_get,
        acacia_window_monitors_get_generation,
        acacia_window_monitors_get_name,
        acacia_window_monitors_get_video_mode,
        acacia_window_open_file_dialog_async_by_id,
        acacia_window_primary_id,
        acacia_window_read_clipboard_text_async_by_id,
        acacia_window_request_attention_by_id,
        acacia_window_request_close_by_id,
        acacia_window_save_file_dialog_async_by_id,
        acacia_window_set_allowed_orientations_by_id,
        acacia_window_set_cursor_lock_mode_by_id,
        acacia_window_set_cursor_visible_by_id,
        acacia_window_set_icon_by_id,
        acacia_window_set_keep_screen_awake_by_id,
        acacia_window_set_maximized_by_id,
        acacia_window_set_min_size_by_id,
        acacia_window_set_mode_by_id,
        acacia_window_set_monitor_by_id,
        acacia_window_set_position_by_id,
        acacia_window_set_present_mode_by_id,
        acacia_window_set_resizable_by_id,
        acacia_window_set_size_by_id,
        acacia_window_set_theme_by_id,
        acacia_window_set_title_by_id,
        acacia_window_set_video_mode_by_id,
        acacia_window_write_clipboard_text_async_by_id,
        #[cfg(feature = "test-fixtures")]
        acacia_test_window_backend_answer_file_dialog,
        #[cfg(feature = "test-fixtures")]
        acacia_test_window_backend_disable_icon_resolver,
        #[cfg(feature = "test-fixtures")]
        acacia_test_window_backend_enable_file_dialogs,
        #[cfg(feature = "test-fixtures")]
        acacia_test_window_backend_install,
        #[cfg(feature = "test-fixtures")]
        acacia_test_window_backend_report_screen,
        #[cfg(feature = "test-fixtures")]
        acacia_test_window_backend_serve_allowed_orientations,
        #[cfg(feature = "test-fixtures")]
        acacia_test_window_backend_serve_clipboard,
        #[cfg(feature = "test-fixtures")]
        acacia_test_window_backend_serve_keep_screen_awake,
    ],
}

pub mod ffi_types {
    include!("ffi_types_window.rs");
}
