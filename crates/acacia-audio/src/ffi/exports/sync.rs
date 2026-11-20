use crate::ffi::event::{change, mutate, read};
use crate::ffi::value;
use crate::{AudioError, AudioEventId, AudioOwnerId};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, Out};

/// Registers a game object and writes its id to `out`. Fails once the owner
/// budget is reached. A null `out` is refused without registering one.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_sync_register_owner(out: Out<'_, u64>) -> StatusCode {
    let out = match value::output(out) {
        Ok(out) => out,
        Err(status) => return status,
    };
    value::write(out, change(|events| Ok(events.register_audio_owner()?.0)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_sync_release_owner(owner: u64) -> StatusCode {
    mutate(|events| events.release_audio_owner(AudioOwnerId(owner)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_sync_owner_live(owner: u64) -> bool {
    read(|events| Ok(events.audio_owner_live(AudioOwnerId(owner)))).unwrap_or(false)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_sync_set_owner_budget(budget: u32) -> StatusCode {
    mutate(|events| events.set_audio_owner_budget(budget as usize))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_sync_set_event_owner(event: u32, owner: u64) -> StatusCode {
    mutate(|events| events.set_audio_owner(AudioEventId(event), AudioOwnerId(owner)))
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_sync_set_owner_parameter(
    owner: u64,
    name: *const u8,
    len: i32,
    value: f32,
) -> StatusCode {
    // SAFETY: the caller passes `name` as null or readable for `len` bytes,
    // as this export's contract states.
    let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
        Ok(name) => name,
        Err(status) => return status,
    };
    mutate(|events| events.set_owner_parameter(AudioOwnerId(owner), name, value))
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_sync_get_owner_parameter(
    owner: u64,
    name: *const u8,
    len: i32,
) -> f32 {
    // SAFETY: the caller passes `name` as null or readable for `len` bytes,
    // as this export's contract states.
    let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
        Ok(name) => name,
        Err(_) => return f32::NAN,
    };
    read(|events| {
        events
            .owner_parameter(AudioOwnerId(owner), name)
            .ok_or_else(|| AudioError::InvalidEvent("unknown owner parameter".into()))
    })
    .unwrap_or(f32::NAN)
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_sync_clear_owner_parameter(
    owner: u64,
    name: *const u8,
    len: i32,
) -> StatusCode {
    // SAFETY: the caller passes `name` as null or readable for `len` bytes,
    // as this export's contract states.
    let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
        Ok(name) => name,
        Err(status) => return status,
    };
    mutate(|events| events.clear_owner_parameter(AudioOwnerId(owner), name))
}

/// `document` is the JSON form of an `AudioStateGroup`.
///
/// # Safety
/// `document` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_sync_register_state_group(
    document: *const u8,
    len: i32,
) -> StatusCode {
    // SAFETY: the caller passes `document` as null or readable for `len`
    // bytes, as this export's contract states.
    let document = match value::name("document", unsafe { abi::utf8(document, len) }) {
        Ok(document) => document,
        Err(status) => return status,
    };
    mutate(|events| {
        let group = serde_json::from_str(document)
            .map_err(|error| AudioError::InvalidEvent(error.to_string()))?;
        events.register_audio_state_group(group)
    })
}

/// # Safety
/// `group` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_sync_unregister_state_group(
    group: *const u8,
    len: i32,
) -> StatusCode {
    // SAFETY: the caller passes `group` as null or readable for `len` bytes,
    // as this export's contract states.
    let group = match value::name("group", unsafe { abi::utf8(group, len) }) {
        Ok(group) => group,
        Err(status) => return status,
    };
    mutate(|events| events.unregister_audio_state_group(group))
}

/// # Safety
/// `group` and `state` must each be null or point to `group_len` and
/// `state_len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_sync_set_state(
    group: *const u8,
    group_len: i32,
    state: *const u8,
    state_len: i32,
) -> StatusCode {
    // SAFETY: the caller passes `group` as null or readable for `group_len`
    // bytes, as this export's contract states.
    let group = match value::name("group", unsafe { abi::utf8(group, group_len) }) {
        Ok(group) => group,
        Err(status) => return status,
    };
    // SAFETY: the caller passes `state` as null or readable for `state_len`
    // bytes, as this export's contract states.
    let state = match value::name("state", unsafe { abi::utf8(state, state_len) }) {
        Ok(state) => state,
        Err(status) => return status,
    };
    mutate(|events| events.set_audio_state(group, state))
}

/// Returns the length of the requested state's name, or -1 for an unknown group.
///
/// # Safety
/// `group` must be null or point to `len` readable bytes. `out` must be null or
/// point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_sync_get_state(
    group: *const u8,
    len: i32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    // SAFETY: the caller passes `group` as null or readable for `len` bytes,
    // as this export's contract states.
    let Ok(group) = value::name("group", unsafe { abi::utf8(group, len) }) else {
        return -1;
    };
    read(|events| {
        let state = events
            .audio_state(group)
            .ok_or_else(|| AudioError::InvalidEvent("unknown audio state group".into()))?;
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        Ok(value::copy_text(state, out))
    })
    .unwrap_or(-1)
}

/// Returns the length of the group's error text, 0 without one, or -1 for an
/// unknown group.
///
/// # Safety
/// `group` must be null or point to `len` readable bytes. `out` must be null or
/// point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_sync_get_state_error(
    group: *const u8,
    len: i32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    // SAFETY: the caller passes `group` as null or readable for `len` bytes,
    // as this export's contract states.
    let Ok(group) = value::name("group", unsafe { abi::utf8(group, len) }) else {
        return -1;
    };
    read(|events| {
        if events.audio_state(group).is_none() {
            return Err(AudioError::InvalidEvent("unknown audio state group".into()));
        }
        let error = events.audio_state_error(group).unwrap_or("");
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        Ok(value::copy_text(error, out))
    })
    .unwrap_or(-1)
}

/// `document` is the JSON form of an `AudioBusBindings` table.
///
/// # Safety
/// `document` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_sync_set_bus_bindings(
    document: *const u8,
    len: i32,
) -> StatusCode {
    // SAFETY: the caller passes `document` as null or readable for `len`
    // bytes, as this export's contract states.
    let document = match value::name("document", unsafe { abi::utf8(document, len) }) {
        Ok(document) => document,
        Err(status) => return status,
    };
    mutate(|events| {
        let table = serde_json::from_str(document)
            .map_err(|error| AudioError::InvalidEvent(error.to_string()))?;
        events.set_audio_bus_bindings(table)
    })
}

/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_sync_get_bus_binding_error(
    index: u32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    read(|events| {
        let error = events
            .audio_bus_binding_error(index as usize)
            .ok_or_else(|| AudioError::InvalidEvent("unknown bus binding".into()))?;
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        Ok(value::copy_text(error.unwrap_or(""), out))
    })
    .unwrap_or(-1)
}

/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_sync_get_bus_meter_error(
    index: u32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    read(|events| {
        let error = events
            .audio_bus_meter_error(index as usize)
            .ok_or_else(|| AudioError::InvalidEvent("unknown bus meter".into()))?;
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        Ok(value::copy_text(error.unwrap_or(""), out))
    })
    .unwrap_or(-1)
}

macro_rules! with_sync_exports {
    ($($exports:tt)*) => {
        use sync::{
            acacia_audio_sync_clear_owner_parameter, acacia_audio_sync_get_bus_binding_error,
            acacia_audio_sync_get_bus_meter_error, acacia_audio_sync_get_owner_parameter,
            acacia_audio_sync_get_state,
            acacia_audio_sync_get_state_error, acacia_audio_sync_owner_live,
            acacia_audio_sync_register_owner, acacia_audio_sync_register_state_group,
            acacia_audio_sync_release_owner, acacia_audio_sync_set_bus_bindings,
            acacia_audio_sync_set_event_owner, acacia_audio_sync_set_owner_budget,
            acacia_audio_sync_set_owner_parameter, acacia_audio_sync_set_state,
            acacia_audio_sync_unregister_state_group,
        };
        mix::with_mix_exports! {
            acacia_audio_sync_clear_owner_parameter,
            acacia_audio_sync_get_bus_binding_error,
            acacia_audio_sync_get_bus_meter_error,
            acacia_audio_sync_get_owner_parameter,
            acacia_audio_sync_get_state,
            acacia_audio_sync_get_state_error,
            acacia_audio_sync_owner_live,
            acacia_audio_sync_register_owner,
            acacia_audio_sync_register_state_group,
            acacia_audio_sync_release_owner,
            acacia_audio_sync_set_bus_bindings,
            acacia_audio_sync_set_event_owner,
            acacia_audio_sync_set_owner_budget,
            acacia_audio_sync_set_owner_parameter,
            acacia_audio_sync_set_state,
            acacia_audio_sync_unregister_state_group,
            $($exports)*
        }
    };
}
pub(super) use with_sync_exports;

#[cfg(test)]
#[path = "../../tests/event/sync/ffi.rs"]
mod tests;
