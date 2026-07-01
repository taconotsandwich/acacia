use acacia_app::{CursorLockMode, FullscreenMode};
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;
use acacia_window::{
    WindowCommand, WindowCommands, WindowDescriptor, WindowId, WindowState, Windows,
    PRIMARY_WINDOW_ID,
};

pub(super) const FFI_ERROR_BOOL: u8 = 255;
pub(super) const FFI_ERROR_ENUM: u8 = 255;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiWindowDescriptor {
    pub title_ptr: *const u8,
    pub title_len: i32,
    pub width: i32,
    pub height: i32,
    pub resizable: u8,
    pub mode: u8,
    pub vsync: u8,
    pub cursor_visible: u8,
    pub cursor_lock_mode: u8,
}

fn ensure_window_resources(world: &mut World) {
    if world.get_resource::<WindowState>().is_none() {
        world.insert_resource(WindowState::default());
    }
    if world.get_resource::<Windows>().is_none() {
        let primary = world
            .get_resource::<WindowState>()
            .cloned()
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
                    return Some(f(state));
                }
                return Some(f(&WindowState::default()));
            }
            return None;
        }
        if id == PRIMARY_WINDOW_ID {
            if let Some(state) = world.get_resource::<WindowState>() {
                Some(f(state))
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

unsafe fn descriptor_from_ffi(
    ptr: *const FfiWindowDescriptor,
) -> Result<WindowDescriptor, StatusCode> {
    if ptr.is_null() {
        set_last_error("window descriptor pointer must not be null");
        return Err(StatusCode::InvalidArgument);
    }
    let ffi = unsafe { *ptr };
    let title = unsafe { read_string(ffi.title_ptr, ffi.title_len) }?;
    if title.trim().is_empty() {
        set_last_error("window title must not be empty");
        return Err(StatusCode::InvalidArgument);
    }
    if ffi.width <= 0 || ffi.height <= 0 {
        set_last_error("window size must be greater than zero");
        return Err(StatusCode::InvalidArgument);
    }
    let Some(fullscreen) = fullscreen_from_u8(ffi.mode) else {
        set_last_error("invalid window mode");
        return Err(StatusCode::InvalidArgument);
    };
    let resizable = bool_from_u8(ffi.resizable, "resizable")?;
    let vsync = bool_from_u8(ffi.vsync, "vsync")?;
    let cursor_visible = bool_from_u8(ffi.cursor_visible, "cursor visible")?;
    let Some(cursor_grab) = cursor_lock_from_u8(ffi.cursor_lock_mode) else {
        set_last_error("invalid cursor lock mode");
        return Err(StatusCode::InvalidArgument);
    };

    Ok(WindowDescriptor {
        title,
        width: ffi.width as u32,
        height: ffi.height as u32,
        resizable,
        fullscreen,
        vsync,
        cursor_visible,
        cursor_grab,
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

#[no_mangle]
pub extern "C" fn acacia_window_primary_id() -> u64 {
    PRIMARY_WINDOW_ID.0
}

#[no_mangle]
pub extern "C" fn acacia_window_exists(window_id: u64) -> u8 {
    read_world(|world| {
        let id = WindowId(window_id);
        if let Some(windows) = world.get_resource::<Windows>() {
            u8::from(windows.contains(id))
        } else {
            u8::from(id == PRIMARY_WINDOW_ID)
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        FFI_ERROR_BOOL
    })
}

#[no_mangle]
pub extern "C" fn acacia_windows_count() -> i32 {
    read_world(|world| {
        world
            .get_resource::<Windows>()
            .map(|windows| windows.len().min(i32::MAX as usize) as i32)
            .unwrap_or(1)
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        i32::MIN
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_windows_get_ids(out_ids: *mut u64, out_len: i32) -> i32 {
    if out_len < 0 {
        set_last_error("window id buffer length must be non-negative");
        return i32::MIN;
    }

    let Some(ids) = read_world(|world| {
        world
            .get_resource::<Windows>()
            .map(|windows| windows.ids().map(|id| id.0).collect::<Vec<_>>())
            .unwrap_or_else(|| vec![PRIMARY_WINDOW_ID.0])
    }) else {
        set_last_error("no world pointer set");
        return i32::MIN;
    };

    let required = ids.len().min(i32::MAX as usize) as i32;
    if out_ids.is_null() || out_len < required {
        return -required;
    }

    unsafe {
        std::ptr::copy_nonoverlapping(ids.as_ptr(), out_ids, ids.len());
    }
    required
}

#[no_mangle]
pub unsafe extern "C" fn acacia_window_create(
    descriptor: *const FfiWindowDescriptor,
    out_window_id: *mut u64,
) -> StatusCode {
    if out_window_id.is_null() {
        set_last_error("out_window_id must not be null");
        return StatusCode::InvalidArgument;
    }
    let descriptor = match unsafe { descriptor_from_ffi(descriptor) } {
        Ok(descriptor) => descriptor,
        Err(status) => return status,
    };

    with_world_mut(|world| {
        ensure_window_resources(world);
        let id = world.resource_mut::<Windows>().create(&descriptor);
        if world.get_resource::<WindowCommands>().is_none() {
            world.insert_resource(WindowCommands::default());
        }
        world
            .resource_mut::<WindowCommands>()
            .create_for(id, descriptor);
        unsafe {
            *out_window_id = id.0;
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

mod properties;
pub use properties::{
    acacia_window_get_cursor_lock_mode_by_id, acacia_window_get_height_by_id,
    acacia_window_get_mode_by_id, acacia_window_get_scale_factor_by_id,
    acacia_window_get_title_by_id, acacia_window_get_width_by_id,
    acacia_window_is_close_requested_by_id, acacia_window_is_cursor_visible_by_id,
    acacia_window_is_focused_by_id, acacia_window_is_minimized_by_id,
    acacia_window_is_resizable_by_id, acacia_window_is_resized_this_frame_by_id,
    acacia_window_is_text_input_enabled_by_id, acacia_window_is_vsync_enabled_by_id,
    acacia_window_request_close_by_id, acacia_window_set_cursor_lock_mode_by_id,
    acacia_window_set_cursor_visible_by_id, acacia_window_set_mode_by_id,
    acacia_window_set_resizable_by_id, acacia_window_set_size_by_id,
    acacia_window_set_text_input_enabled_by_id, acacia_window_set_title_by_id,
    acacia_window_set_vsync_by_id,
};

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup_world() -> World {
        let mut world = World::new();
        world.insert_resource(WindowState {
            id: PRIMARY_WINDOW_ID,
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
            text_input_enabled: false,
        });
        world.insert_resource(WindowCommands::default());
        world
    }

    #[test]
    fn window_reads_runtime_state() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        assert_eq!(acacia_window_get_width_by_id(PRIMARY_WINDOW_ID.0), 1280);
        assert_eq!(acacia_window_get_height_by_id(PRIMARY_WINDOW_ID.0), 720);
        assert_eq!(
            acacia_window_get_scale_factor_by_id(PRIMARY_WINDOW_ID.0),
            2.0
        );
        assert_eq!(acacia_window_is_focused_by_id(PRIMARY_WINDOW_ID.0), 0);
        assert_eq!(acacia_window_is_minimized_by_id(PRIMARY_WINDOW_ID.0), 1);
        assert_eq!(
            acacia_window_is_resized_this_frame_by_id(PRIMARY_WINDOW_ID.0),
            1
        );

        clear_world_ptr();
    }

    #[test]
    fn window_title_uses_buffer_contract() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let required =
            unsafe { acacia_window_get_title_by_id(PRIMARY_WINDOW_ID.0, std::ptr::null_mut(), 0) };
        assert_eq!(required, -7);

        let mut bytes = [0_u8; 7];
        let written = unsafe {
            acacia_window_get_title_by_id(
                PRIMARY_WINDOW_ID.0,
                bytes.as_mut_ptr(),
                bytes.len() as i32,
            )
        };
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
            unsafe {
                acacia_window_set_title_by_id(
                    PRIMARY_WINDOW_ID.0,
                    title.as_ptr(),
                    title.len() as i32,
                )
            },
            StatusCode::Ok
        );
        assert_eq!(
            acacia_window_set_size_by_id(PRIMARY_WINDOW_ID.0, 800, 600),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_window_set_mode_by_id(PRIMARY_WINDOW_ID.0, 1),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_window_set_resizable_by_id(PRIMARY_WINDOW_ID.0, 0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_window_set_vsync_by_id(PRIMARY_WINDOW_ID.0, 0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_window_set_cursor_visible_by_id(PRIMARY_WINDOW_ID.0, 0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_window_set_cursor_lock_mode_by_id(PRIMARY_WINDOW_ID.0, 1),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_window_set_text_input_enabled_by_id(PRIMARY_WINDOW_ID.0, 1),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_window_request_close_by_id(PRIMARY_WINDOW_ID.0),
            StatusCode::Ok
        );

        let state = world.resource::<WindowState>();
        assert_eq!(state.title, "Game");
        assert_eq!(state.width, 800);
        assert_eq!(state.height, 600);
        assert_eq!(state.fullscreen, FullscreenMode::Borderless);
        assert!(!state.resizable);
        assert!(!state.vsync);
        assert!(!state.cursor_visible);
        assert_eq!(state.cursor_grab, CursorLockMode::Locked);
        assert!(state.text_input_enabled);
        assert_eq!(
            acacia_window_is_text_input_enabled_by_id(PRIMARY_WINDOW_ID.0),
            1
        );
        assert!(state.close_requested);
        let primary = world.resource::<Windows>().primary().unwrap();
        assert_eq!(primary.title, "Game");
        assert_eq!(primary.width, 800);
        assert!(primary.close_requested);
        assert_eq!(world.resource::<WindowCommands>().queue.len(), 9);

        clear_world_ptr();
    }

    #[test]
    fn window_create_allocates_id_lists_state_and_queues_create() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let title = b"Tool";
        let descriptor = FfiWindowDescriptor {
            title_ptr: title.as_ptr(),
            title_len: title.len() as i32,
            width: 640,
            height: 480,
            resizable: 1,
            mode: 0,
            vsync: 1,
            cursor_visible: 1,
            cursor_lock_mode: 0,
        };
        let mut window_id = 0_u64;

        assert_eq!(
            unsafe { acacia_window_create(&descriptor, &mut window_id) },
            StatusCode::Ok
        );

        assert_ne!(window_id, PRIMARY_WINDOW_ID.0);
        assert_eq!(acacia_window_exists(window_id), 1);
        assert_eq!(acacia_windows_count(), 2);
        assert_eq!(acacia_window_get_width_by_id(window_id), 640);
        assert_eq!(acacia_window_get_height_by_id(window_id), 480);

        let required = unsafe { acacia_windows_get_ids(std::ptr::null_mut(), 0) };
        assert_eq!(required, -2);
        let mut ids = [0_u64; 2];
        let written = unsafe { acacia_windows_get_ids(ids.as_mut_ptr(), ids.len() as i32) };
        assert_eq!(written, 2);
        assert_eq!(ids, [PRIMARY_WINDOW_ID.0, window_id]);

        let commands = world.resource::<WindowCommands>();
        assert!(matches!(
            &commands.queue[0],
            WindowCommand::Create { id, descriptor }
                if *id == WindowId(window_id) && descriptor.title == "Tool"
        ));

        clear_world_ptr();
    }

    #[test]
    fn targeted_window_setters_update_target_state_and_queue_targeted_commands() {
        let mut world = setup_world();
        world.insert_resource(Windows::from_primary(
            world.resource::<WindowState>().clone(),
        ));
        let descriptor = WindowDescriptor {
            title: "Tool".to_string(),
            width: 640,
            height: 480,
            ..WindowDescriptor::default()
        };
        let id = world.resource_mut::<Windows>().create(&descriptor);
        set_world_ptr(&mut world as *mut World);

        assert_eq!(acacia_window_set_size_by_id(id.0, 320, 200), StatusCode::Ok);
        assert_eq!(acacia_window_set_resizable_by_id(id.0, 0), StatusCode::Ok);
        assert_eq!(acacia_window_request_close_by_id(id.0), StatusCode::Ok);

        let state = world.resource::<Windows>().get(id).unwrap();
        assert_eq!(state.width, 320);
        assert_eq!(state.height, 200);
        assert!(!state.resizable);
        assert!(state.close_requested);
        assert_eq!(world.resource::<WindowState>().title, "Initial");

        let commands = world.resource::<WindowCommands>();
        assert!(matches!(
            commands.queue[0],
            WindowCommand::SetSize {
                id: command_id,
                width: 320,
                height: 200
            } if command_id == id
        ));
        assert!(matches!(
            commands.queue[2],
            WindowCommand::RequestClose { id: command_id } if command_id == id
        ));

        clear_world_ptr();
    }

    #[test]
    fn invalid_window_values_return_errors() {
        assert_eq!(
            acacia_window_set_size_by_id(PRIMARY_WINDOW_ID.0, 0, 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_window_set_mode_by_id(PRIMARY_WINDOW_ID.0, 255),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_window_set_cursor_lock_mode_by_id(PRIMARY_WINDOW_ID.0, 255),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_window_set_title_by_id(PRIMARY_WINDOW_ID.0, std::ptr::null(), 0) },
            StatusCode::InvalidArgument
        );
        let blank = b"   ";
        assert_eq!(
            unsafe {
                acacia_window_set_title_by_id(
                    PRIMARY_WINDOW_ID.0,
                    blank.as_ptr(),
                    blank.len() as i32,
                )
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_window_set_title_by_id(PRIMARY_WINDOW_ID.0, blank.as_ptr(), -1) },
            StatusCode::InvalidArgument
        );
    }
}
