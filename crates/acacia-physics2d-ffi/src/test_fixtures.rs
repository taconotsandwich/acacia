use acacia_physics2d::{
    CharacterController2D, Collider2D, ColliderProps2D, Joint2D, PrevWorldTransform2D, Rigidbody2D,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::world_ptr::with_world_mut;

/// Register physics components in a world installed by the native test fixture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics2d_test_world_register_components() -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        match with_world_mut(|world| {
            world.register_component::<Rigidbody2D>("Rigidbody2D");
            world.register_component::<Collider2D>("Collider2D");
            world.register_component::<ColliderProps2D>("ColliderProps2D");
            world.register_component::<PrevWorldTransform2D>("PrevWorldTransform2D");
            world.register_component::<Joint2D>("Joint2D");
            world.register_component::<CharacterController2D>("CharacterController2D");
        }) {
            Some(()) => StatusCode::Ok,
            None => {
                set_last_error("no test world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
