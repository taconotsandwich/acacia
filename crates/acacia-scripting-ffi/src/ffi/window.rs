use acacia_app::{CursorLockMode, FullscreenMode};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;
use acacia_window::{WindowCommand, WindowCommands, WindowState};

const FFI_ERROR_BOOL: u8 = 255;
const FFI_ERROR_ENUM: u8 = 255;

fn with_window_state<T, F: Fn(&WindowState) -> T>(f: F) -> Option<T> {
    read_world(|world| {
        if let Some(state) = world.get_resource::<WindowState>() {
            f(state)
        } else {
            f(&WindowState::default())
        }
    })
}

fn update_state_and_queue(
    update: impl FnOnce(&mut WindowState),
    command: WindowCommand,
) -> StatusCode {
    with_world_mut(|world| {
        if world.get_resource::<WindowState>().is_none() {
            world.insert_resource(WindowState::default());
        }
        update(world.resource_mut::<WindowState>());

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

fn fullscreen_to_u8(mode: FullscreenMode) -> u8 {
    match mode {
        FullscreenMode::Windowed => 0,
        FullscreenMode::Borderless => 1,
        FullscreenMode::Exclusive => 2,
    }
}

fn fullscreen_from_u8(mode: u8) -> Option<FullscreenMode> {
    match mode {
        0 => Some(FullscreenMode::Windowed),
        1 => Some(FullscreenMode::Borderless),
        2 => Some(FullscreenMode::Exclusive),
        _ => None,
    }
}

fn cursor_lock_to_u8(mode: CursorLockMode) -> u8 {
    match mode {
        CursorLockMode::None => 0,
        CursorLockMode::Locked => 1,
        CursorLockMode::Confined => 2,
    }
}

fn cursor_lock_from_u8(mode: u8) -> Option<CursorLockMode> {
    match mode {
        0 => Some(CursorLockMode::None),
        1 => Some(CursorLockMode::Locked),
        2 => Some(CursorLockMode::Confined),
        _ => None,
    }
}

fn bool_from_u8(value: u8, name: &str) -> Result<bool, StatusCode> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => {
            set_last_error(&format!("{name} must be 0 or 1"));
            Err(StatusCode::InvalidArgument)
        }
    }
}

unsafe fn read_string(ptr: *const u8, len: i32) -> Result<String, StatusCode> {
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

unsafe fn write_string(value: &str, out_buf: *mut u8, buf_len: i32) -> i32 {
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

#[no_mangle]
pub extern "C" fn acacia_window_get_width() -> i32 {
    with_window_state(|state| state.width.min(i32::MAX as u32) as i32).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_window_get_height() -> i32 {
    with_window_state(|state| state.height.min(i32::MAX as u32) as i32).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_window_set_size(width: i32, height: i32) -> StatusCode {
    if width <= 0 || height <= 0 {
        set_last_error("window size must be greater than zero");
        return StatusCode::InvalidArgument;
    }

    let width = width as u32;
    let height = height as u32;
    update_state_and_queue(
        |state| {
            state.width = width;
            state.height = height;
            state.resized = true;
        },
        WindowCommand::SetSize(width, height),
    )
}

#[no_mangle]
pub unsafe extern "C" fn acacia_window_get_title(out_buf: *mut u8, buf_len: i32) -> i32 {
    let Some(title) = with_window_state(|state| state.title.clone()) else {
        set_last_error("no world pointer set");
        return i32::MIN;
    };
    unsafe { write_string(&title, out_buf, buf_len) }
}

#[no_mangle]
pub unsafe extern "C" fn acacia_window_set_title(ptr: *const u8, len: i32) -> StatusCode {
    let title = match unsafe { read_string(ptr, len) } {
        Ok(value) => value,
        Err(status) => return status,
    };
    if title.trim().is_empty() {
        set_last_error("window title must not be empty");
        return StatusCode::InvalidArgument;
    }
    let command_title = title.clone();
    update_state_and_queue(
        |state| state.title = title,
        WindowCommand::SetTitle(command_title),
    )
}

#[no_mangle]
pub extern "C" fn acacia_window_get_scale_factor() -> f64 {
    with_window_state(|state| state.scale_factor).unwrap_or(f64::NAN)
}

#[no_mangle]
pub extern "C" fn acacia_window_is_focused() -> u8 {
    with_window_state(|state| u8::from(state.focused)).unwrap_or(FFI_ERROR_BOOL)
}

#[no_mangle]
pub extern "C" fn acacia_window_is_minimized() -> u8 {
    with_window_state(|state| u8::from(state.minimized)).unwrap_or(FFI_ERROR_BOOL)
}

#[no_mangle]
pub extern "C" fn acacia_window_is_close_requested() -> u8 {
    with_window_state(|state| u8::from(state.close_requested)).unwrap_or(FFI_ERROR_BOOL)
}

#[no_mangle]
pub extern "C" fn acacia_window_is_resized_this_frame() -> u8 {
    with_window_state(|state| u8::from(state.resized)).unwrap_or(FFI_ERROR_BOOL)
}

#[no_mangle]
pub extern "C" fn acacia_window_get_mode() -> u8 {
    with_window_state(|state| fullscreen_to_u8(state.fullscreen)).unwrap_or(FFI_ERROR_ENUM)
}

#[no_mangle]
pub extern "C" fn acacia_window_set_mode(mode: u8) -> StatusCode {
    let Some(fullscreen) = fullscreen_from_u8(mode) else {
        set_last_error("invalid window mode");
        return StatusCode::InvalidArgument;
    };

    update_state_and_queue(
        |state| state.fullscreen = fullscreen,
        WindowCommand::SetFullscreen(fullscreen),
    )
}

#[no_mangle]
pub extern "C" fn acacia_window_is_resizable() -> u8 {
    with_window_state(|state| u8::from(state.resizable)).unwrap_or(FFI_ERROR_BOOL)
}

#[no_mangle]
pub extern "C" fn acacia_window_set_resizable(resizable: u8) -> StatusCode {
    let resizable = match bool_from_u8(resizable, "resizable") {
        Ok(value) => value,
        Err(status) => return status,
    };
    update_state_and_queue(
        |state| state.resizable = resizable,
        WindowCommand::SetResizable(resizable),
    )
}

#[no_mangle]
pub extern "C" fn acacia_window_is_vsync_enabled() -> u8 {
    with_window_state(|state| u8::from(state.vsync)).unwrap_or(FFI_ERROR_BOOL)
}

#[no_mangle]
pub extern "C" fn acacia_window_set_vsync(vsync: u8) -> StatusCode {
    let vsync = match bool_from_u8(vsync, "vsync") {
        Ok(value) => value,
        Err(status) => return status,
    };
    update_state_and_queue(|state| state.vsync = vsync, WindowCommand::SetVsync(vsync))
}

#[no_mangle]
pub extern "C" fn acacia_window_is_cursor_visible() -> u8 {
    with_window_state(|state| u8::from(state.cursor_visible)).unwrap_or(FFI_ERROR_BOOL)
}

#[no_mangle]
pub extern "C" fn acacia_window_set_cursor_visible(visible: u8) -> StatusCode {
    let visible = match bool_from_u8(visible, "cursor visible") {
        Ok(value) => value,
        Err(status) => return status,
    };
    update_state_and_queue(
        |state| state.cursor_visible = visible,
        WindowCommand::SetCursorVisible(visible),
    )
}

#[no_mangle]
pub extern "C" fn acacia_window_get_cursor_lock_mode() -> u8 {
    with_window_state(|state| cursor_lock_to_u8(state.cursor_grab)).unwrap_or(FFI_ERROR_ENUM)
}

#[no_mangle]
pub extern "C" fn acacia_window_set_cursor_lock_mode(mode: u8) -> StatusCode {
    let Some(cursor_lock) = cursor_lock_from_u8(mode) else {
        set_last_error("invalid cursor lock mode");
        return StatusCode::InvalidArgument;
    };

    update_state_and_queue(
        |state| state.cursor_grab = cursor_lock,
        WindowCommand::SetCursorGrab(cursor_lock),
    )
}

#[no_mangle]
pub extern "C" fn acacia_window_request_close() -> StatusCode {
    update_state_and_queue(|state| state.close_requested = true, WindowCommand::Close)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup_world() -> World {
        let mut world = World::new();
        world.insert_resource(WindowState {
            title: "Initial".to_string(),
            width: 1280,
            height: 720,
            scale_factor: 2.0,
            focused: false,
            minimized: true,
            close_requested: false,
            resized: true,
            fullscreen: FullscreenMode::Windowed,
            resizable: true,
            vsync: true,
            cursor_visible: true,
            cursor_grab: CursorLockMode::None,
        });
        world.insert_resource(WindowCommands::default());
        world
    }

    #[test]
    fn window_reads_runtime_state() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        assert_eq!(acacia_window_get_width(), 1280);
        assert_eq!(acacia_window_get_height(), 720);
        assert_eq!(acacia_window_get_scale_factor(), 2.0);
        assert_eq!(acacia_window_is_focused(), 0);
        assert_eq!(acacia_window_is_minimized(), 1);
        assert_eq!(acacia_window_is_resized_this_frame(), 1);

        clear_world_ptr();
    }

    #[test]
    fn window_title_uses_buffer_contract() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let required = unsafe { acacia_window_get_title(std::ptr::null_mut(), 0) };
        assert_eq!(required, -7);

        let mut bytes = [0_u8; 7];
        let written = unsafe { acacia_window_get_title(bytes.as_mut_ptr(), bytes.len() as i32) };
        assert_eq!(written, 7);
        assert_eq!(std::str::from_utf8(&bytes).unwrap(), "Initial");

        clear_world_ptr();
    }

    #[test]
    fn window_setters_update_state_and_queue_backend_commands() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let title = b"Game";
        assert_eq!(
            unsafe { acacia_window_set_title(title.as_ptr(), title.len() as i32) },
            StatusCode::Ok
        );
        assert_eq!(acacia_window_set_size(800, 600), StatusCode::Ok);
        assert_eq!(acacia_window_set_mode(1), StatusCode::Ok);
        assert_eq!(acacia_window_set_resizable(0), StatusCode::Ok);
        assert_eq!(acacia_window_set_vsync(0), StatusCode::Ok);
        assert_eq!(acacia_window_set_cursor_visible(0), StatusCode::Ok);
        assert_eq!(acacia_window_set_cursor_lock_mode(1), StatusCode::Ok);
        assert_eq!(acacia_window_request_close(), StatusCode::Ok);

        let state = world.resource::<WindowState>();
        assert_eq!(state.title, "Game");
        assert_eq!(state.width, 800);
        assert_eq!(state.height, 600);
        assert_eq!(state.fullscreen, FullscreenMode::Borderless);
        assert!(!state.resizable);
        assert!(!state.vsync);
        assert!(!state.cursor_visible);
        assert_eq!(state.cursor_grab, CursorLockMode::Locked);
        assert!(state.close_requested);
        assert_eq!(world.resource::<WindowCommands>().queue.len(), 8);

        clear_world_ptr();
    }

    #[test]
    fn invalid_window_values_return_errors() {
        assert_eq!(acacia_window_set_size(0, 1), StatusCode::InvalidArgument);
        assert_eq!(acacia_window_set_mode(255), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_window_set_cursor_lock_mode(255),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_window_set_title(std::ptr::null(), 0) },
            StatusCode::InvalidArgument
        );
        let blank = b"   ";
        assert_eq!(
            unsafe { acacia_window_set_title(blank.as_ptr(), blank.len() as i32) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_window_set_title(blank.as_ptr(), -1) },
            StatusCode::InvalidArgument
        );
    }
}
