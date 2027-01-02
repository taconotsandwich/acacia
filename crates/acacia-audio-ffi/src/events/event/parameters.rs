use super::{instance, mutate, read};
use crate::value;
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::RawId as _;
use acacia_ffi_abi as abi;
use acacia_scripting_core::StatusCode;

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_event_set_parameter(
    id: u32,
    name: *const u8,
    len: i32,
    value: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` as null or readable for `len` bytes,
        // as this export's contract states.
        let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
            Ok(name) => name,
            Err(status) => return status,
        };
        mutate(|events| events.set_parameter(AudioEventId::from_raw(id), name, value))
    })
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_event_get_parameter(id: u32, name: *const u8, len: i32) -> f32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` as null or readable for `len` bytes,
        // as this export's contract states.
        let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
            Ok(name) => name,
            Err(_) => return f32::NAN,
        };
        read(|events| {
            instance(events, id)?;
            events
                .parameter(AudioEventId::from_raw(id), name)
                .ok_or_else(|| AudioError::InvalidEvent("unknown parameter".into()))
        })
        .unwrap_or(f32::NAN)
    })
}

/// # Safety
/// `name` and `label` must each be null or point to readable bytes of their
/// respective lengths.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_event_set_parameter_label(
    id: u32,
    name: *const u8,
    len: i32,
    label: *const u8,
    label_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` as null or readable for `len` bytes,
        // as this export's contract states.
        let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
            Ok(name) => name,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `label` as null or readable for `label_len`
        // bytes, as this export's contract states.
        let label = match value::name("label", unsafe { abi::utf8(label, label_len) }) {
            Ok(label) => label,
            Err(status) => return status,
        };
        mutate(|events| events.set_parameter_label(AudioEventId::from_raw(id), name, label))
    })
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_set_global_parameter(name: *const u8, len: i32, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` as null or readable for `len` bytes,
        // as this export's contract states.
        let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
            Ok(name) => name,
            Err(status) => return status,
        };
        mutate(|events| events.set_global_parameter(name, value))
    })
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_get_global_parameter(name: *const u8, len: i32) -> f32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` as null or readable for `len` bytes,
        // as this export's contract states.
        let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
            Ok(name) => name,
            Err(_) => return f32::NAN,
        };
        read(|events| {
            events
                .global_parameter(name)
                .ok_or_else(|| AudioError::InvalidEvent("unknown global parameter".into()))
        })
        .unwrap_or(f32::NAN)
    })
}
