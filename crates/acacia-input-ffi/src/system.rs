use acacia_ffi_abi::{ArgError, Out};
use acacia_input::engine::InputState;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiBool, StatusCode, report};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_has_keyboard() -> FfiBool {
    acacia_ffi_abi::guard(|| has_device("Keyboard"))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_has_mouse() -> FfiBool {
    acacia_ffi_abi::guard(|| has_device("Mouse"))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_get_frame_number() -> u64 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| acacia_input::engine::InputState::of(&world.resource::<acacia_input::Input>()).frame)
            .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_get_frame_delta() -> f64 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| acacia_input::engine::InputState::of(&world.resource::<acacia_input::Input>()).frame_delta)
            .unwrap_or(0.0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_motion_sensors_get_enabled(out_enabled: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_enabled.is_null() {
            return report("out_enabled", ArgError::Null { len: None });
        }
        crate::read_input(|input| {
            out_enabled.write(u8::from(input.motion_sensors_enabled()));
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_motion_sensors_set_enabled(enabled: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let enabled = match enabled {
            0 => false,
            1 => true,
            _ => {
                set_last_error("motion sensors enabled must be 0 or 1");
                return StatusCode::InvalidArgument;
            }
        };
        crate::write_input(|input| {
            input.set_motion_sensors_enabled(enabled);
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_motion_sensor_permission(out_permission: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_permission.is_null() {
            return report("out_permission", ArgError::Null { len: None });
        }
        crate::read_input(|input| {
            out_permission.write(input.motion_sensor_permission() as u8);
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

fn has_device(layout: &str) -> FfiBool {
    FfiBool::from(
        with_world(|world| {
            world
                .get_resource::<acacia_input::Input>()
                .is_some_and(|input| InputState::of(&input).has_device(layout))
        })
        .unwrap_or(false),
    )
}
