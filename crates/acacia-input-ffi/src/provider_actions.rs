#[cfg(feature = "input-maps")]
use super::provider_state::{Providers, lock};
use crate::ffi_types::FfiControlValue;
use acacia_core::{Quaternion, Vector2, Vector3};
#[cfg(feature = "input-maps")]
use acacia_ffi_abi::{ArgError, In, Out, copy_truncating, query_out_slice, required, slice};
#[cfg(not(feature = "input-maps"))]
use acacia_ffi_abi::{In, Out};
use acacia_input::InputValue;
#[cfg(feature = "input-maps")]
use acacia_input::engine::InputState;
#[cfg(feature = "input-maps")]
use acacia_input::{ActionId, InputDeviceId, InputResolution, ProviderActionEvent};
#[cfg(not(feature = "input-maps"))]
use acacia_scripting_core::StatusCode;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::ffi::access::{read_resource, read_world};
#[cfg(feature = "input-maps")]
use acacia_scripting_core::{StatusCode, report};

/// # Safety
/// For a custom value (`value_type` 255), `payload` points to `payload_len`
/// readable bytes, or `payload_len` is 0. Other values never read it.
///
/// For a custom value, a negative `payload_len`, or a null `payload` with a
/// nonzero `payload_len`, is refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_provider_write_action(
    context: u64,
    user: i32,
    action: u64,
    value: In<'_, FfiControlValue>,
    payload: *const u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((context, user, action, value, payload), StatusCode::Unsupported, {
            let value = match required(value) {
                Ok(value) => value,
                Err(err) => return report("value", err),
            };
            // Only a custom value carries payload bytes.
            let payload_len = if value.value_type == 255 { value.payload_len } else { 0 };
            // SAFETY: C# passes `payload` as the custom value's `payload_len` readable bytes.
            let payload = match unsafe { slice(payload, payload_len) } {
                Ok(payload) => payload,
                Err(err) => return report("payload", err),
            };
            let Some(decoded) = decode_value(value, payload) else {
                return StatusCode::InvalidArgument;
            };
            read_world(|world| {
                let Some(providers) = world.get_resource::<Providers>() else {
                    return StatusCode::InvalidHandle;
                };
                let Some(session) = providers.contexts.get(&context) else {
                    return StatusCode::InvalidHandle;
                };
                let Some(input_res) = world.get_resource::<acacia_input::Input>() else {
                    return StatusCode::InvalidHandle;
                };
                let input = InputState::of(&input_res);
                let Some(user) = u32::try_from(user).ok().and_then(|user| input.user_at(user)) else {
                    return StatusCode::InvalidHandle;
                };
                let devices = session
                    .devices
                    .keys()
                    .copied()
                    .map(InputDeviceId)
                    .filter(|id| input.device_is_eligible(user, *id))
                    .collect::<Vec<_>>();
                if devices.is_empty() {
                    return StatusCode::InvalidHandle;
                }
                let action = ActionId(action);
                let Some(expected) = input.action_maps.action_value_type(action) else {
                    return StatusCode::InvalidArgument;
                };
                if acacia_input::engine::input_value_kind_number(expected) != value.value_type
                    || !input.action_maps.validate_action_value(expected, &decoded)
                {
                    return StatusCode::InvalidArgument;
                }
                let mut state = lock(&session.state);
                if state.closed || state.resolution != InputResolution::Actions {
                    return StatusCode::InvalidHandle;
                }
                state.actions.push(ProviderActionEvent {
                    user,
                    action,
                    value: decoded,
                    devices,
                });
                StatusCode::Ok
            })
            .unwrap_or(StatusCode::InternalError)
        })
    })
}

/// Decodes a control value; a custom value's first number is its actuation
/// amount, and its bytes are `payload`, which must
/// hold exactly its `payload_len` bytes.
pub(super) fn decode_value(value: &FfiControlValue, payload: &[u8]) -> Option<InputValue> {
    let values = [
        value.value_f0,
        value.value_f1,
        value.value_f2,
        value.value_f3,
        value.value_f4,
        value.value_f5,
        value.value_f6,
    ];
    if !values.iter().all(|value| value.is_finite()) {
        return None;
    }
    let [x, y, z, a, b, c, d] = values;
    Some(match value.value_type {
        1 if x == 0.0 || x == 1.0 => InputValue::Button(x != 0.0),
        2 => InputValue::Axis(x),
        3 => InputValue::Vector2(Vector2::new(x, y)),
        4 => InputValue::Vector3(Vector3::new(x, y, z)),
        5 => InputValue::Quaternion(Quaternion::new(x, y, z, a)),
        6 => InputValue::Pose {
            position: Vector3::new(x, y, z),
            rotation: Quaternion::new(a, b, c, d),
        },
        255 if value.custom_type_id != 0 && value.custom_schema_hash != 0 && value.custom_actuated <= 1 => {
            if usize::try_from(value.payload_len).ok()? != payload.len() {
                return None;
            }
            InputValue::custom_with_actuation(
                value.custom_type_id,
                value.custom_schema_hash,
                value.custom_actuated != 0,
                x,
                payload.to_vec(),
            )
        }
        _ => return None,
    })
}

/// # Safety
/// `out_maps` is null or points to `capacity` writable ids. A null user output
/// peeks; a complete copy consumes only this managed notification.
///
/// When `out_user` is non-null, a negative `capacity`, or a misaligned
/// `out_maps` with a nonzero `capacity`, is refused with the last error set; a
/// null `out_maps` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_provider_take_maps(
    context: u64,
    out_user: Out<'_, i32>,
    out_maps: *mut u64,
    capacity: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((context, out_user, out_maps, capacity), -1, {
            // SAFETY: C# passes `out_maps` as `capacity` writable ids, or null to query the count.
            let out_maps = unsafe { query_out_slice(out_maps, capacity) };
            read_resource::<Providers, _>(|providers| {
                let Some(session) = providers.contexts.get(&context) else {
                    return -1;
                };
                let mut state = lock(&session.state);
                let Some((user, maps)) = state.maps.front() else {
                    return -1;
                };
                let count = maps.len() as i32;
                if out_user.is_null() {
                    return count;
                };
                // A bad buffer answers like one that is too small, plus the last error.
                let out_maps = match out_maps {
                    Ok(out_maps) => out_maps,
                    Err(err) => {
                        report("out_maps", err);
                        return count;
                    }
                };
                let Some(slots) = out_maps.get_mut(..maps.len()) else {
                    return count;
                };
                out_user.write(user.index().and_then(|index| i32::try_from(index).ok()).unwrap_or(-1));
                for (slot, map) in slots.iter_mut().zip(maps) {
                    slot.write(map.0);
                }
                state.maps.pop_front();
                count
            })
            .unwrap_or(-1)
        })
    })
}

/// # Safety
/// `buffer` is null or points to `capacity` writable bytes.
///
/// A negative `capacity` is refused with the last error set; a null `buffer` is
/// a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_provider_map_name(map: u64, buffer: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((map, buffer, capacity), 0, {
            // SAFETY: C# passes `buffer` as `capacity` writable bytes, or null to query the length.
            let buffer = match unsafe { query_out_slice(buffer, capacity) } {
                Ok(buffer) => buffer,
                Err(err) => {
                    report("buffer", err);
                    return 0;
                }
            };
            crate::read_input(|input| {
                input
                    .action_maps
                    .maps
                    .values()
                    .find(|entry| entry.map_id.0 == map)
                    .map_or(0, |entry| {
                        copy_truncating(buffer, entry.name.as_bytes()).required as i32
                    })
            })
            .unwrap_or(0)
        })
    })
}

/// The panel opens after releasing the world borrow.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_open_binding_panel(user: i32, out_opened: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((user, out_opened), StatusCode::Unsupported, {
            if out_opened.is_null() {
                return report("out_opened", ArgError::Null { len: None });
            }
            let prepared = crate::write_input(|input| {
                let user = u32::try_from(user).ok().and_then(|user| input.user_at(user))?;
                input.binding_panel(user).ok()
            });
            let Ok(Some(panel)) = prepared else {
                return StatusCode::InvalidHandle;
            };
            let opened = panel.is_some_and(acacia_input::provider::InputBindingPanel::open);
            out_opened.write(u8::from(opened));
            StatusCode::Ok
        })
    })
}
