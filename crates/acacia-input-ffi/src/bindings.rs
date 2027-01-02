#[cfg(feature = "input-maps")]
use super::names::{intern, name};
#[cfg(feature = "input-maps")]
use crate::ffi_types::FfiInputBindingKey;
#[cfg(feature = "input-maps")]
use crate::ffi_types::FfiInputBindingState;
use crate::ffi_types::FfiInputProcessorOverrides;
#[cfg(not(feature = "input-maps"))]
use crate::ffi_types::{FfiInputBindingKey, FfiInputBindingState};
#[cfg(feature = "input-maps")]
use acacia_ffi_abi::{ArgError, In, Out, required, utf8};
#[cfg(not(feature = "input-maps"))]
use acacia_ffi_abi::{In, Out};
#[cfg(feature = "input-maps")]
use acacia_input::engine::InputState;
#[cfg(feature = "input-maps")]
use acacia_input::{ActionId, BindingError, InputBindingSlot, InputCompositePart, InputProcessorOverrides};
#[cfg(not(feature = "input-maps"))]
use acacia_scripting_core::StatusCode;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::error_buffer::set_last_error;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::{StatusCode, report};

#[cfg(feature = "input-maps")]
pub(super) fn part(value: u8) -> Result<InputCompositePart, BindingError> {
    use InputCompositePart::*;
    [None, Up, Down, Left, Right, Negative, Positive, Modifier, Modifier2]
        .get(value as usize)
        .copied()
        .ok_or(BindingError::InvalidPart)
}

#[cfg(feature = "input-maps")]
pub(super) fn resolve(input: &InputState, key: &FfiInputBindingKey) -> Result<InputBindingSlot, BindingError> {
    let user = u32::try_from(key.user_index)
        .ok()
        .and_then(|id| input.user_at(id))
        .ok_or(BindingError::InvalidSlot)?;
    let scheme = if key.scheme_id == 0 {
        ""
    } else {
        name(input, key.scheme_id).ok_or(BindingError::InvalidSlot)?
    };
    let part = part(key.part)?;
    if key.binding_id == 0 {
        input.binding_slot(user, ActionId(key.action_id), scheme, key.index, part)
    } else {
        input.binding_slot_by_id(
            user,
            ActionId(key.action_id),
            scheme,
            name(input, key.binding_id).ok_or(BindingError::InvalidSlot)?,
            part,
        )
    }
}

#[cfg(feature = "input-maps")]
pub(super) fn empty_key() -> FfiInputBindingKey {
    FfiInputBindingKey {
        user_index: -1,
        action_id: 0,
        scheme_id: 0,
        binding_id: 0,
        index: 0,
        part: 0,
    }
}

#[cfg(feature = "input-maps")]
pub(super) fn encode(input: &mut InputState, slot: &InputBindingSlot) -> FfiInputBindingKey {
    FfiInputBindingKey {
        user_index: slot.user().index().map_or(-1, |index| index as i32),
        action_id: slot.action().0,
        scheme_id: intern(input, slot.scheme()),
        binding_id: intern(input, slot.binding_id().unwrap_or("")),
        index: input.binding_index(slot).unwrap_or_default(),
        part: slot.part() as u8,
    }
}

#[cfg(feature = "input-maps")]
pub(super) fn status(result: Result<(), BindingError>) -> StatusCode {
    match result {
        Ok(()) => StatusCode::Ok,
        Err(error) => {
            crate::errors::refuse(&error);
            StatusCode::InvalidArgument
        }
    }
}

/// # Safety
/// `scheme_ptr` points to `scheme_len` readable bytes, or `scheme_len` is 0.
///
/// A negative `scheme_len`, or a null `scheme_ptr` with a nonzero `scheme_len`,
/// is refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_binding_count(
    user_index: i32,
    action_id: u64,
    scheme_ptr: *const u8,
    scheme_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((user_index, action_id, scheme_ptr, scheme_len), -1, {
            // SAFETY: C# passes `scheme_ptr` as `scheme_len` readable UTF-8 bytes.
            let scheme = match unsafe { utf8(scheme_ptr, scheme_len) } {
                Ok(scheme) => scheme,
                Err(err) => {
                    report("scheme_ptr", err);
                    return -1;
                }
            };
            crate::read_input(|input| {
                let count = u32::try_from(user_index)
                    .ok()
                    .and_then(|index| input.user_at(index))
                    .ok_or(BindingError::InvalidUser(acacia_input::InputUserError::InvalidUser))
                    .and_then(|user| input.binding_count(user, ActionId(action_id), scheme));
                match count {
                    Ok(count) => i32::try_from(count).unwrap_or(i32::MAX),
                    Err(error) => {
                        crate::errors::refuse(&error);
                        -1
                    }
                }
            })
            .unwrap_or(-1)
        })
    })
}

/// # Safety
/// `scheme_ptr` points to `scheme_len` readable bytes, or `scheme_len` is 0.
///
/// A negative `scheme_len`, or a null `scheme_ptr` with a nonzero `scheme_len`,
/// is refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_binding_resolve(
    user_index: i32,
    action_id: u64,
    scheme_ptr: *const u8,
    scheme_len: i32,
    index: u32,
    part_value: u8,
    out_key: Out<'_, FfiInputBindingKey>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!(
            (
                user_index, action_id, scheme_ptr, scheme_len, index, part_value, out_key
            ),
            StatusCode::Unsupported,
            {
                // SAFETY: C# passes `scheme_ptr` as `scheme_len` readable UTF-8 bytes.
                let scheme = match unsafe { utf8(scheme_ptr, scheme_len) } {
                    Ok(scheme) => scheme,
                    Err(err) => return report("scheme_ptr", err),
                };
                if out_key.is_null() {
                    return report("out_key", ArgError::Null { len: None });
                }
                crate::write_input(|input| {
                    status((|| {
                        let user = u32::try_from(user_index)
                            .ok()
                            .and_then(|id| input.user_at(id))
                            .ok_or(BindingError::InvalidSlot)?;
                        let slot = input.binding_slot(user, ActionId(action_id), scheme, index, part(part_value)?)?;
                        out_key.write(encode(input, &slot));
                        Ok(())
                    })())
                })
                .unwrap_or(StatusCode::InternalError)
            }
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_binding_get_state(
    key: In<'_, FfiInputBindingKey>,
    out_state: Out<'_, FfiInputBindingState>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((key, out_state), StatusCode::Unsupported, {
            let key = match required(key) {
                Ok(key) => key,
                Err(err) => return report("key", err),
            };
            if out_state.is_null() {
                return report("out_state", ArgError::Null { len: None });
            }
            crate::write_input(|input| {
                status((|| {
                    let slot = resolve(input, key)?;
                    let path = input.binding_path(&slot)?.to_owned();
                    let default_path = input.binding_default_path(&slot)?.to_owned();
                    let usage = input.binding_usage(&slot)?.unwrap_or("").to_owned();
                    let action_name = input
                        .action_maps
                        .maps
                        .values()
                        .find_map(|map| {
                            map.actions
                                .values()
                                .find(|action| action.action_id == slot.action())
                                .map(|action| format!("{}/{}", map.name, action.name))
                        })
                        .unwrap_or_default();
                    let display = input.binding_display_name(&slot)?;
                    out_state.write(FfiInputBindingState {
                        index: input.binding_index(&slot)?,
                        path: intern(input, &path),
                        default_path: intern(input, &default_path),
                        usage: intern(input, &usage),
                        action_name: intern(input, &action_name),
                        display_name: intern(input, &display),
                        overridden: u8::from(input.binding_is_overridden(&slot)?),
                    });
                    Ok(())
                })())
            })
            .unwrap_or(StatusCode::InternalError)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_binding_override(key: In<'_, FfiInputBindingKey>, path: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((key, path), StatusCode::Unsupported, {
            let key = match required(key) {
                Ok(key) => key,
                Err(err) => return report("key", err),
            };
            crate::write_input(|input| {
                status((|| {
                    let slot = resolve(input, key)?;
                    let path = name(input, path)
                        .filter(|path| input.layouts().control(path).is_some())
                        .ok_or(BindingError::EmptyPath)?
                        .to_owned();
                    input.override_binding(&slot, &path)
                })())
            })
            .unwrap_or(StatusCode::InternalError)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_binding_reset(key: In<'_, FfiInputBindingKey>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((key), StatusCode::Unsupported, {
            let key = match required(key) {
                Ok(key) => key,
                Err(err) => return report("key", err),
            };
            crate::write_input(|input| {
                status((|| {
                    let slot = resolve(input, key)?;
                    input.reset_binding(&slot)
                })())
            })
            .unwrap_or(StatusCode::InternalError)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_bindings_reset(user_index: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((user_index), StatusCode::Unsupported, {
            super::user_access::write_user(
                user_index,
                BindingError::InvalidUser(acacia_input::InputUserError::InvalidUser),
                |input, user| status(input.reset_all_bindings(user)),
            )
            .unwrap_or_else(|status| status)
        })
    })
}

/// The overrides as C# reads them: each flag a 0 or 1 byte, and a dead
/// zone of 0 behind `has_deadzone` 0 when there is none.
#[cfg(feature = "input-maps")]
fn ffi_processor_overrides(overrides: InputProcessorOverrides) -> FfiInputProcessorOverrides {
    FfiInputProcessorOverrides {
        scale_x: overrides.scale.x,
        scale_y: overrides.scale.y,
        deadzone: overrides.deadzone.unwrap_or(0.0),
        invert_x: u8::from(overrides.invert_x),
        invert_y: u8::from(overrides.invert_y),
        has_deadzone: u8::from(overrides.deadzone.is_some()),
    }
}

/// The overrides C# passed, or `None` for a flag byte other than 0 or 1.
#[cfg(feature = "input-maps")]
fn processor_overrides(overrides: FfiInputProcessorOverrides) -> Option<InputProcessorOverrides> {
    let flag = |byte: u8| match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    let mut read = InputProcessorOverrides::default()
        .with_scale([overrides.scale_x, overrides.scale_y].into())
        .with_invert_x(flag(overrides.invert_x)?)
        .with_invert_y(flag(overrides.invert_y)?);
    read.deadzone = flag(overrides.has_deadzone)?.then_some(overrides.deadzone);
    Some(read)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_processor_overrides_get(
    user_index: i32,
    action_id: u64,
    out_overrides: Out<'_, FfiInputProcessorOverrides>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((user_index, action_id, out_overrides), StatusCode::Unsupported, {
            if out_overrides.is_null() {
                return report("out_overrides", ArgError::Null { len: None });
            }
            crate::read_input(|input| match super::user_access::user_handle(input, user_index) {
                Ok(user) => status(input.processor_overrides(user, ActionId(action_id)).map(|overrides| {
                    out_overrides.write(ffi_processor_overrides(overrides));
                })),
                Err(status) => {
                    crate::errors::refuse(&BindingError::InvalidUser(acacia_input::InputUserError::InvalidUser));
                    status
                }
            })
            .unwrap_or(StatusCode::InternalError)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_processor_overrides_set(
    user_index: i32,
    action_id: u64,
    overrides: FfiInputProcessorOverrides,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((user_index, action_id, overrides), StatusCode::Unsupported, {
            let Some(overrides) = processor_overrides(overrides) else {
                set_last_error("processor override flags must be 0 or 1");
                return StatusCode::InvalidArgument;
            };
            super::user_access::write_user(
                user_index,
                BindingError::InvalidUser(acacia_input::InputUserError::InvalidUser),
                |input, user| status(input.set_processor_overrides(user, ActionId(action_id), overrides)),
            )
            .unwrap_or_else(|status| status)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_binding_conflict(
    key: In<'_, FfiInputBindingKey>,
    path: u32,
    out_key: Out<'_, FfiInputBindingKey>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((key, path, out_key), StatusCode::Unsupported, {
            let key = match required(key) {
                Ok(key) => key,
                Err(err) => return report("key", err),
            };
            if out_key.is_null() {
                return report("out_key", ArgError::Null { len: None });
            }
            crate::write_input(|input| {
                status((|| {
                    let slot = resolve(input, key)?;
                    let path = name(input, path).ok_or(BindingError::EmptyPath)?;
                    let found = input.try_find_binding_conflict(&slot, path)?;
                    let key = found.as_ref().map_or_else(empty_key, |slot| encode(input, slot));
                    out_key.write(key);
                    Ok(())
                })())
            })
            .unwrap_or(StatusCode::InternalError)
        })
    })
}
