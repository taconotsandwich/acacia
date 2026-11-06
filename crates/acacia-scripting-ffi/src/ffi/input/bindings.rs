use super::helpers::decode_str;
use super::names::name;
use acacia_input::{ActionId, BindingError, InputBindingSlot, InputCompositePart, InputResource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource, write_resource};
use acacia_scripting_core::{FfiInputBindingKey, FfiInputBindingState, StatusCode};

pub(super) fn intern(input: &mut InputResource, text: &str) -> u32 {
    if text.is_empty() {
        0
    } else {
        input.interner.intern(text) + 1
    }
}

pub(super) fn part(value: u8) -> Result<InputCompositePart, BindingError> {
    use InputCompositePart::*;
    [
        None, Up, Down, Left, Right, Negative, Positive, Modifier, Modifier2,
    ]
    .get(value as usize)
    .copied()
    .ok_or(BindingError::InvalidPart)
}

pub(super) fn resolve(
    input: &InputResource,
    key: &FfiInputBindingKey,
) -> Result<InputBindingSlot, BindingError> {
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

pub(super) fn encode(input: &mut InputResource, slot: &InputBindingSlot) -> FfiInputBindingKey {
    FfiInputBindingKey {
        user_index: slot.user().index().map_or(-1, |index| index as i32),
        action_id: slot.action().0,
        scheme_id: intern(input, slot.scheme()),
        binding_id: intern(input, slot.binding_id().unwrap_or("")),
        index: input.binding_index(slot).unwrap_or_default(),
        part: slot.part() as u8,
    }
}

pub(super) fn status(result: Result<(), BindingError>) -> StatusCode {
    match result {
        Ok(()) => StatusCode::Ok,
        Err(error) => {
            set_last_error(&error.to_string());
            StatusCode::InvalidArgument
        }
    }
}

/// # Safety
/// `scheme_ptr` points to `scheme_len` UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_binding_count(
    user_index: i32,
    action_id: u64,
    scheme_ptr: *const u8,
    scheme_len: i32,
) -> i32 {
    let Some(scheme) = (unsafe {
        if scheme_len == 0 {
            Some("")
        } else {
            decode_str(scheme_ptr, scheme_len)
        }
    }) else {
        return -1;
    };
    read_resource::<InputResource, _>(|input| {
        let user = input.user_at(u32::try_from(user_index).ok()?)?;
        i32::try_from(
            input
                .binding_count(user, ActionId(action_id), scheme)
                .ok()?,
        )
        .ok()
    })
    .ok()
    .flatten()
    .unwrap_or(-1)
}

/// # Safety
/// The scheme points to UTF-8 bytes; `out_key` points to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_binding_resolve(
    user_index: i32,
    action_id: u64,
    scheme_ptr: *const u8,
    scheme_len: i32,
    index: u32,
    part_value: u8,
    out_key: *mut FfiInputBindingKey,
) -> StatusCode {
    let Some(scheme) = (unsafe {
        if scheme_len == 0 {
            Some("")
        } else {
            decode_str(scheme_ptr, scheme_len)
        }
    }) else {
        return StatusCode::InvalidArgument;
    };
    if out_key.is_null() {
        return StatusCode::InvalidArgument;
    }
    write_resource::<InputResource, _>(|input| {
        status((|| {
            let user = u32::try_from(user_index)
                .ok()
                .and_then(|id| input.user_at(id))
                .ok_or(BindingError::InvalidSlot)?;
            let slot =
                input.binding_slot(user, ActionId(action_id), scheme, index, part(part_value)?)?;
            unsafe {
                out_key.write(encode(input, &slot));
            }
            Ok(())
        })())
    })
    .unwrap_or(StatusCode::InternalError)
}

/// # Safety
/// `key` is readable; `out_state` points to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_binding_get_state(
    key: *const FfiInputBindingKey,
    out_state: *mut FfiInputBindingState,
) -> StatusCode {
    if key.is_null() || out_state.is_null() {
        return StatusCode::InvalidArgument;
    }
    write_resource::<InputResource, _>(|input| {
        status((|| {
            let slot = resolve(input, unsafe { &*key })?;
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
            let device = input.binding_device(&slot)?;
            let display = super::binding_display::display(input, device, &path);
            unsafe {
                out_state.write(FfiInputBindingState {
                    index: input.binding_index(&slot)?,
                    path: intern(input, &path),
                    default_path: intern(input, &default_path),
                    usage: intern(input, &usage),
                    action_name: intern(input, &action_name),
                    display_name: intern(input, &display),
                    overridden: u8::from(input.binding_is_overridden(&slot)?),
                });
            }
            Ok(())
        })())
    })
    .unwrap_or(StatusCode::InternalError)
}

/// # Safety
/// `key` points to a readable binding key.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_binding_override(
    key: *const FfiInputBindingKey,
    path: u32,
) -> StatusCode {
    if key.is_null() {
        return StatusCode::InvalidArgument;
    }
    write_resource::<InputResource, _>(|input| {
        status((|| {
            let slot = resolve(input, unsafe { &*key })?;
            let path = name(input, path)
                .filter(|path| input.layouts().control(path).is_some())
                .ok_or(BindingError::EmptyPath)?
                .to_owned();
            input.override_binding(&slot, &path)
        })())
    })
    .unwrap_or(StatusCode::InternalError)
}

/// # Safety
/// `key` points to a readable binding key.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_binding_reset(key: *const FfiInputBindingKey) -> StatusCode {
    if key.is_null() {
        return StatusCode::InvalidArgument;
    }
    write_resource::<InputResource, _>(|input| {
        status((|| {
            let slot = resolve(input, unsafe { &*key })?;
            input.reset_binding(&slot)
        })())
    })
    .unwrap_or(StatusCode::InternalError)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_bindings_reset(user_index: i32) -> StatusCode {
    super::user_access::write_user(user_index, |input, user| {
        status(input.reset_all_bindings(user))
    })
    .unwrap_or_else(|status| status)
}

/// # Safety
/// `key` is readable; `out_key` points to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_binding_conflict(
    key: *const FfiInputBindingKey,
    path: u32,
    out_key: *mut FfiInputBindingKey,
) -> StatusCode {
    if key.is_null() || out_key.is_null() {
        return StatusCode::InvalidArgument;
    }
    write_resource::<InputResource, _>(|input| {
        status((|| {
            let slot = resolve(input, unsafe { &*key })?;
            let path = name(input, path).ok_or(BindingError::EmptyPath)?;
            let found = input.try_find_binding_conflict(&slot, path)?;
            let key = found
                .as_ref()
                .map_or_else(empty_key, |slot| encode(input, slot));
            unsafe {
                out_key.write(key);
            }
            Ok(())
        })())
    })
    .unwrap_or(StatusCode::InternalError)
}
