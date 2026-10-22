use super::common::action_id_from_ffi;
use acacia_ecs::World;
use acacia_input::{ActionPhase, ActionValue, FrameActionState, FrameInput, InputResource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::{FfiActionPhase, StatusCode};

/// Allocates a `World` holding a default `InputResource`, sets it as the
/// calling thread's script world, and returns it as an opaque handle. Returns
/// zero when a world is already set on this thread.
///
/// For the managed test suite, which has no engine world of its own; pair
/// every install with [`acacia_input_test_world_uninstall`].
#[no_mangle]
pub extern "C" fn acacia_input_test_world_install() -> u64 {
    let mut world = Box::new(World::new());
    world.insert_resource(InputResource::new());
    let ptr = Box::into_raw(world);
    if !set_world_ptr(ptr) {
        drop(unsafe { Box::from_raw(ptr) });
        set_last_error("script world pointer already set");
        return 0;
    }
    ptr as u64
}

/// Clears the script world set by [`acacia_input_test_world_install`] and
/// frees it. Returns 0 when `handle` is zero or the world could not be cleared.
///
/// # Safety
/// `handle` must be zero or a value [`acacia_input_test_world_install`]
/// returned on this thread and not yet uninstalled.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_test_world_uninstall(handle: u64) -> u8 {
    if handle == 0 || !clear_world_ptr() {
        return 0;
    }
    drop(unsafe { Box::from_raw(handle as *mut World) });
    1
}

/// Injects one frame in which the Button action `action_id` (an FFI action
/// id) enters `phase`, and polls it, so the next event drain reports it.
#[no_mangle]
pub extern "C" fn acacia_input_test_world_inject_button(
    action_id: u64,
    phase: FfiActionPhase,
) -> StatusCode {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        set_last_error("invalid action id");
        return StatusCode::InvalidArgument;
    };
    let phase = crate::conversions::action_phase_from_ffi(phase);
    let pressed = matches!(phase, ActionPhase::Started | ActionPhase::Performed);
    let status = with_world_mut(|world| {
        let Some(input) = world.get_resource_mut::<InputResource>() else {
            set_last_error("no input resource");
            return StatusCode::InternalError;
        };
        let frame = input.frame + 1;
        input.inject_frame_input(FrameInput {
            frame,
            timestamp: 0.0,
            actions: vec![FrameActionState {
                action_id,
                phase,
                value: ActionValue::Bool(pressed),
            }],
        });
        match input.poll_tick() {
            Ok(()) => StatusCode::Ok,
            Err(error) => {
                set_last_error(&format!("input poll failed: {error}"));
                StatusCode::InternalError
            }
        }
    });
    status.unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}
