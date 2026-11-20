use acacia_input::pointer::{PointerCapabilities, PointerOperation};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;

fn check_pointer(world: &acacia_ecs::World, operation: PointerOperation) -> Result<(), StatusCode> {
    let capabilities = world
        .get_resource::<PointerCapabilities>()
        .map(|value| *value)
        .unwrap_or_default();
    capabilities.action(operation).map(|_| ()).map_err(|error| {
        set_last_error(&error.to_string());
        StatusCode::Unsupported
    })
}

/// Ensure `CursorState` resource exists, inserting a default if absent.
fn ensure_cursor_state(world: &mut acacia_ecs::world::World) -> &mut acacia_input::CursorState {
    if world.get_resource::<acacia_input::CursorState>().is_none() {
        world.insert_resource(acacia_input::CursorState::new());
    }
    world.resource_mut::<acacia_input::CursorState>()
}

/// Set a custom cursor texture. Pass `texture_handle = 0` to restore the
/// default OS cursor.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cursor_set_custom(
    texture_handle: u64,
    hotspot_x: f32,
    hotspot_y: f32,
    mode: u8,
) -> StatusCode {
    if mode > 1 || !hotspot_x.is_finite() || !hotspot_y.is_finite() {
        set_last_error("invalid cursor mode or hotspot");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        if let Err(status) = check_pointer(
            world,
            PointerOperation::CustomImage {
                reset: texture_handle == 0,
            },
        ) {
            return status;
        }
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

#[cfg(test)]
#[path = "../../tests/ffi/input/cursor.rs"]
mod tests;
