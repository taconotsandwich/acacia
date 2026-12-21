use acacia_ffi_abi::{copy_truncating, query_out_slice};
use acacia_input::{InputDeviceId, InputProvider};
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::report;

// ---------------------------------------------------------------------------
// System queries
// ---------------------------------------------------------------------------

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_count() -> i32 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            input.providers.devices().len() as i32
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_id(index: i32) -> u32 {
    acacia_ffi_abi::guard(|| {
        if index < 0 {
            return u32::MAX;
        }
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            input
                .providers
                .devices()
                .get(index as usize)
                .map(|device| device.id.0)
                .unwrap_or(u32::MAX)
        })
        .unwrap_or(u32::MAX)
    })
}

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable bytes.
///
/// A negative `out_capacity` is refused with the last error set; a null
/// `out_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_device_type(device_id: u32, out_ptr: *mut u8, out_capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `out_capacity` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return 0;
            }
        };
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            let Some(device) = input
                .providers
                .devices()
                .iter()
                .find(|device| device.id == InputDeviceId(device_id))
            else {
                return 0;
            };
            copy_truncating(out, device.layout.as_bytes()).required as i32
        })
        .unwrap_or(0)
    })
}

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable bytes.
///
/// A negative `out_capacity` is refused with the last error set; a null
/// `out_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_device_name(device_id: u32, out_ptr: *mut u8, out_capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `out_capacity` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return 0;
            }
        };
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            let Some(device) = input
                .providers
                .devices()
                .iter()
                .find(|device| device.id == InputDeviceId(device_id))
            else {
                return 0;
            };
            copy_truncating(out, device.name.as_bytes()).required as i32
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_control_count(device_id: u32) -> i32 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            input
                .providers
                .devices()
                .iter()
                .find(|device| device.id == InputDeviceId(device_id))
                .map(|device| device.controls.len() as i32)
                .unwrap_or(0)
        })
        .unwrap_or(0)
    })
}

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable bytes.
///
/// A negative `out_capacity` is refused with the last error set; a null
/// `out_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_device_control_name(
    device_id: u32,
    control_index: i32,
    out_ptr: *mut u8,
    out_capacity: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        if control_index < 0 {
            return 0;
        }
        // SAFETY: C# passes `out_ptr` as `out_capacity` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return 0;
            }
        };
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            let Some(device) = input
                .providers
                .devices()
                .iter()
                .find(|device| device.id == InputDeviceId(device_id))
            else {
                return 0;
            };
            let Some(control) = device.controls.get(control_index as usize) else {
                return 0;
            };
            copy_truncating(out, control.name.as_bytes()).required as i32
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_control_value_kind(device_id: u32, control_index: i32) -> u8 {
    acacia_ffi_abi::guard(|| {
        if control_index < 0 {
            return 0;
        }
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            let Some(device) = input
                .providers
                .devices()
                .iter()
                .find(|device| device.id == InputDeviceId(device_id))
            else {
                return 0;
            };
            device
                .controls
                .get(control_index as usize)
                .map(|control| control.value_type.ffi_kind())
                .unwrap_or(0)
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_control_binding_kind(device_id: u32, control_index: i32) -> u8 {
    acacia_ffi_abi::guard(|| {
        if control_index < 0 {
            return 0;
        }
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            let Some(device) = input
                .providers
                .devices()
                .iter()
                .find(|device| device.id == InputDeviceId(device_id))
            else {
                return 0;
            };
            device
                .controls
                .get(control_index as usize)
                .map(|control| control.binding_kind.ffi_kind())
                .unwrap_or(0)
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_control_value_type_id(device_id: u32, control_index: i32) -> u64 {
    acacia_ffi_abi::guard(|| {
        if control_index < 0 {
            return 0;
        }
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            let Some(device) = input
                .providers
                .devices()
                .iter()
                .find(|device| device.id == InputDeviceId(device_id))
            else {
                return 0;
            };
            device
                .controls
                .get(control_index as usize)
                .map(|control| control.value_type.type_id())
                .unwrap_or(0)
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_control_value_schema_hash(device_id: u32, control_index: i32) -> u64 {
    acacia_ffi_abi::guard(|| {
        if control_index < 0 {
            return 0;
        }
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            let Some(device) = input
                .providers
                .devices()
                .iter()
                .find(|device| device.id == InputDeviceId(device_id))
            else {
                return 0;
            };
            device
                .controls
                .get(control_index as usize)
                .map(|control| {
                    #[cfg(feature = "input-maps")]
                    {
                        input.action_maps.value_type_schema_hash(&control.value_type)
                    }
                    #[cfg(not(feature = "input-maps"))]
                    {
                        let _ = control;
                        0
                    }
                })
                .unwrap_or(0)
        })
        .unwrap_or(0)
    })
}
