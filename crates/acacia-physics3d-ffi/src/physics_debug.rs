use acacia_physics3d::{PhysicsDebugConfig, PhysicsDebugFlags};
use acacia_scripting_core::{StatusCode, checked_write};

const DEBUG_OVERLAY_KEY: &str = "acacia.physics_debug.config";
const MISSING_DEBUG: &str = "PhysicsDebugConfig resource not found";

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics_debug_set_enabled(enabled: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        checked_write::write_resource::<PhysicsDebugConfig, _, &'static str>(
            DEBUG_OVERLAY_KEY,
            MISSING_DEBUG,
            |_| Ok(enabled != 0),
            |config, val| {
                config.enabled = val;
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics_debug_set_flags(flags: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        checked_write::write_resource::<PhysicsDebugConfig, _, &'static str>(
            DEBUG_OVERLAY_KEY,
            MISSING_DEBUG,
            |_| Ok(PhysicsDebugFlags::from_bits_truncate(flags)),
            |config, val| {
                config.flags = val;
            },
        )
    })
}
