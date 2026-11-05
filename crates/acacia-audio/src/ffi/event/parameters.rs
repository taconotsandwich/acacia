use super::{instance, mutate, read};
use crate::ffi::value;
use crate::{AudioError, AudioEventId};
use acacia_scripting_core::StatusCode;

/// # Safety
/// `name` must point to `len` readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_event_set_parameter(
    id: u32,
    name: *const u8,
    len: i32,
    value: f32,
) -> StatusCode {
    let name = match unsafe { value::name(name, len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    mutate(|events| events.set_parameter(AudioEventId(id), name, value))
}

/// # Safety
/// `name` must point to `len` readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_event_get_parameter(
    id: u32,
    name: *const u8,
    len: i32,
) -> f32 {
    let name = match unsafe { value::name(name, len) } {
        Ok(name) => name,
        Err(_) => return f32::NAN,
    };
    read(|events| {
        instance(events, id)?;
        events
            .parameter(AudioEventId(id), name)
            .ok_or_else(|| AudioError::InvalidEvent("unknown parameter".into()))
    })
    .unwrap_or(f32::NAN)
}

/// # Safety
/// `name` and `label` must point to readable UTF-8 bytes of their respective lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_event_set_parameter_label(
    id: u32,
    name: *const u8,
    len: i32,
    label: *const u8,
    label_len: i32,
) -> StatusCode {
    let name = match unsafe { value::name(name, len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    let label = match unsafe { value::name(label, label_len) } {
        Ok(label) => label,
        Err(status) => return status,
    };
    mutate(|events| events.set_parameter_label(AudioEventId(id), name, label))
}

/// # Safety
/// `name` must point to `len` readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_set_global_parameter(
    name: *const u8,
    len: i32,
    value: f32,
) -> StatusCode {
    let name = match unsafe { value::name(name, len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    mutate(|events| events.set_global_parameter(name, value))
}

/// # Safety
/// `name` must point to `len` readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_get_global_parameter(name: *const u8, len: i32) -> f32 {
    let name = match unsafe { value::name(name, len) } {
        Ok(name) => name,
        Err(_) => return f32::NAN,
    };
    read(|events| {
        events
            .global_parameter(name)
            .ok_or_else(|| AudioError::InvalidEvent("unknown global parameter".into()))
    })
    .unwrap_or(f32::NAN)
}
