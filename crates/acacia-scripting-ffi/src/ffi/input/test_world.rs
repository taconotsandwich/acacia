use acacia_ecs::World;
use acacia_input::InputResource;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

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
