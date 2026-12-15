use acacia_physics3d::{PhysicsDebugConfig, PhysicsDebugFlags};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics_debug_set_enabled(enabled: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        match with_world_mut(|world| match world.get_resource_mut::<PhysicsDebugConfig>() {
            Some(config) => {
                config.enabled = enabled != 0;
                StatusCode::Ok
            }
            None => {
                set_last_error("PhysicsDebugConfig resource not found");
                StatusCode::InternalError
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics_debug_set_flags(flags: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        match with_world_mut(|world| match world.get_resource_mut::<PhysicsDebugConfig>() {
            Some(config) => {
                config.flags = PhysicsDebugFlags::from_bits_truncate(flags);
                StatusCode::Ok
            }
            None => {
                set_last_error("PhysicsDebugConfig resource not found");
                StatusCode::InternalError
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
