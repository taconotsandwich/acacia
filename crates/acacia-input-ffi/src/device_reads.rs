use super::common::{action_value_to_ffi_control_value, validated_control_value};
use super::names::name;
use crate::ffi_types::FfiControlValue;
use acacia_input::{ActionValue, ControlId, DeviceId, InputProvider, InputResource};
use acacia_scripting_core::abi::{ArgError, Out, query_out_slice};
use acacia_scripting_core::ffi::access::{read_resource, write_resource};
use acacia_scripting_core::{StatusCode, report};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_connected(device: u32) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read_resource::<InputResource, _>(|input| {
            u8::from(input.providers.devices().iter().any(|info| info.id.0 == device))
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_user(device: u32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((device), -1, {
            read_resource::<InputResource, _>(|input| {
                input
                    .users()
                    .find(|user| {
                        input
                            .user(*user)
                            .is_ok_and(|state| state.paired_devices().any(|id| id.0 == device))
                    })
                    .and_then(|user| user.index())
                    .map_or(-1, |index| index as i32)
            })
            .unwrap_or(-1)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_layout(device: u32) -> u32 {
    acacia_scripting_core::abi::guard(|| {
        write_resource::<InputResource, _>(|input| {
            let layout = input
                .providers
                .devices()
                .iter()
                .find(|info| info.id.0 == device)
                .map(|info| info.layout.clone());
            layout
                .filter(|name| input.layouts().get(name).is_some())
                .map_or(0, |name| input.interner.intern(&name) + 1)
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_control_path(device: u32, index: i32) -> u32 {
    acacia_scripting_core::abi::guard(|| {
        if index < 0 {
            return 0;
        }
        write_resource::<InputResource, _>(|input| {
            let path = input
                .providers
                .devices()
                .iter()
                .find(|info| info.id.0 == device)
                .and_then(|info| {
                    let control = info.controls.get(index as usize)?;
                    input
                        .layouts()
                        .get(&info.layout)?
                        .control(&control.name)
                        .map(|control| control.path())
                });
            path.map_or(0, |path| input.interner.intern(&path) + 1)
        })
        .unwrap_or(0)
    })
}

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable ids.
///
/// A negative `out_capacity`, or a misaligned `out_ptr` with a nonzero
/// `out_capacity`, is refused with the last error set; a null `out_ptr` is a
/// size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_device_control_usages(
    device: u32,
    control: u32,
    out_ptr: *mut u32,
    out_capacity: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `out_capacity` writable ids, or null to query the count.
        let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return 0;
            }
        };
        write_resource::<InputResource, _>(|input| {
            let Some(path) = name(input, control) else {
                return 0;
            };
            let Some(info) = input.providers.devices().iter().find(|info| info.id.0 == device) else {
                return 0;
            };
            let Some(layout) = input.layouts().get(&info.layout) else {
                return 0;
            };
            let usages: Vec<String> = layout
                .usages()
                .into_iter()
                .filter_map(|(usage, default)| {
                    let moved = input.providers.usage_control(info.id, usage);
                    let matches = moved.map_or_else(|| default.path() == path, |moved| moved == path);
                    matches.then(|| usage.to_owned())
                })
                .collect();
            for (slot, usage) in out.iter_mut().zip(&usages) {
                slot.write(input.interner.intern(usage) + 1);
            }
            usages.len() as i32
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_control_edge(device: u32, control: u32, started: u8) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        let Some(control) = control.checked_sub(1).map(ControlId) else {
            return 0;
        };
        if started > 1 {
            return 0;
        }
        read_resource::<InputResource, _>(|input| {
            u8::from(input.device_control_edge(DeviceId(device), control, started != 0))
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_read_device_control(
    device: u32,
    control: u32,
    out_value: Out<'_, FfiControlValue>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        let value = read_resource::<InputResource, _>(|input| {
            let value = control.checked_sub(1).map_or(ActionValue::None, |id| {
                input.device_control_value(DeviceId(device), ControlId(id))
            });
            action_value_to_ffi_control_value(&validated_control_value(input, value))
        })
        .unwrap_or_else(|_| action_value_to_ffi_control_value(&ActionValue::None));
        out_value.write(value);
        StatusCode::Ok
    })
}
