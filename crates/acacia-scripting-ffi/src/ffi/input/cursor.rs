use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::StatusCode;

/// Ensure `CursorState` resource exists, inserting a default if absent.
fn ensure_cursor_state(world: &mut acacia_ecs::world::World) -> &mut acacia_input::CursorState {
    if world.get_resource::<acacia_input::CursorState>().is_none() {
        world.insert_resource(acacia_input::CursorState::new());
    }
    world.resource_mut::<acacia_input::CursorState>()
}

/// Set a custom cursor texture. Pass `texture_handle = 0` to restore the
/// default OS cursor.
#[no_mangle]
pub extern "C" fn acacia_cursor_set_custom(
    texture_handle: u64,
    hotspot_x: f32,
    hotspot_y: f32,
    mode: u8,
) -> StatusCode {
    match with_world_mut(|world| {
        let cursor = ensure_cursor_state(world);
        cursor.set_custom(texture_handle, hotspot_x, hotspot_y, mode);
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set cursor visibility. `visible = 1` means visible, `0` means hidden.
#[no_mangle]
pub extern "C" fn acacia_cursor_set_visible(visible: u8) -> StatusCode {
    match with_world_mut(|world| {
        let cursor = ensure_cursor_state(world);
        cursor.visible = visible != 0;
        cursor.dirty = true;
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set cursor lock mode. `mode`: 0 = None, 1 = Locked, 2 = Confined.
#[no_mangle]
pub extern "C" fn acacia_cursor_set_lock_mode(mode: u8) -> StatusCode {
    match with_world_mut(|world| {
        let cursor = ensure_cursor_state(world);
        cursor.lock_mode = acacia_input::CursorLockMode::from_u8(mode);
        cursor.dirty = true;
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
