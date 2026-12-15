use super::status_from_audio_error;
use crate::value;
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioEventId;
use acacia_audio_event::AudioEvents;
use acacia_audio_event::event::EventInstance;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, Out};
use acacia_scripting_core::assets::loaded_asset;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource, write_resource};

pub(super) mod concurrency;
mod effects;
mod listeners;
mod modulation;
mod nested;
mod parameters;
mod placement;
mod routing;
mod time_stretch;
mod transition;
pub use concurrency::{
    acacia_audio_concurrency_configure, acacia_audio_concurrency_get, acacia_audio_concurrency_remove,
    acacia_audio_event_get_concurrency_owner, acacia_audio_event_set_concurrency_owner,
};
pub use effects::{
    acacia_audio_event_get_effect_bypass, acacia_audio_event_get_effect_count, acacia_audio_event_get_effect_kind,
    acacia_audio_event_get_effect_param, acacia_audio_event_get_effect_param_bool,
    acacia_audio_event_get_effect_param_count, acacia_audio_event_get_effect_param_data,
    acacia_audio_event_get_effect_param_info, acacia_audio_event_get_effect_param_int,
    acacia_audio_event_get_effect_param_name, acacia_audio_event_set_effect_bypass,
    acacia_audio_event_set_effect_param, acacia_audio_event_set_effect_param_bool,
    acacia_audio_event_set_effect_param_data, acacia_audio_event_set_effect_param_int,
};
pub use listeners::{
    acacia_audio_event_get_effective_listeners, acacia_audio_event_get_listeners, acacia_audio_event_set_listeners,
};
pub use modulation::{acacia_audio_event_get_modulator, acacia_audio_event_set_modulator};
pub use nested::{
    acacia_audio_event_get_asset_reference, acacia_audio_event_get_bus, acacia_audio_event_get_child,
    acacia_audio_event_get_inherit_bus, acacia_audio_event_get_inherit_parameters, acacia_audio_event_get_parent,
    acacia_audio_event_set_inherit_bus, acacia_audio_event_set_inherit_parameters,
};
pub use parameters::{
    acacia_audio_event_get_parameter, acacia_audio_event_set_parameter, acacia_audio_event_set_parameter_label,
    acacia_audio_get_global_parameter, acacia_audio_set_global_parameter,
};
pub use placement::acacia_audio_event_set_placement;
pub use routing::{acacia_audio_event_get_send, acacia_audio_event_remove_send, acacia_audio_event_set_send};
pub use time_stretch::{
    acacia_audio_event_get_time_stretch, acacia_audio_event_set_tempo, acacia_audio_event_set_time_stretch,
    acacia_audio_event_set_transpose_semitones,
};
pub use transition::{acacia_audio_event_cancel_transition, acacia_audio_event_get_transition_status};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_snapshot_intensity(id: u32) -> f32 {
    acacia_scripting_core::abi::guard(|| read(|events| events.snapshot_intensity(AudioEventId(id))).unwrap_or(f32::NAN))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_snapshot_intensity(
    id: u32,
    intensity: f32,
    seconds: f32,
    shape: u8,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        mutate(|events| {
            events.set_snapshot_intensity(
                AudioEventId(id),
                intensity,
                crate::conversions::fade::resolve_fade(seconds, shape)?,
            )
        })
    })
}

pub(super) fn change<T>(operation: impl FnOnce(&mut AudioEvents) -> Result<T, AudioError>) -> Result<T, StatusCode> {
    write_resource::<AudioEvents, _>(operation)
        .map_err(missing_resource)?
        .map_err(status_from_audio_error)
}

pub(super) fn mutate(operation: impl FnOnce(&mut AudioEvents) -> Result<(), AudioError>) -> StatusCode {
    change(operation).map_or_else(|status| status, |()| StatusCode::Ok)
}

pub(super) fn read<T>(operation: impl FnOnce(&AudioEvents) -> Result<T, AudioError>) -> Result<T, StatusCode> {
    read_resource::<AudioEvents, _>(operation)
        .map_err(missing_resource)?
        .map_err(status_from_audio_error)
}

fn missing_resource(status: StatusCode) -> StatusCode {
    set_last_error("AudioEvents resource or world not found");
    status
}

pub(super) fn instance(events: &AudioEvents, id: u32) -> Result<&EventInstance, AudioError> {
    events
        .instance(AudioEventId(id))
        .filter(|instance| !instance.is_released())
        .ok_or_else(|| AudioError::InvalidEvent("unknown or released event".into()))
}

/// A null `out` is rejected without creating an event.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_create(asset: u64, out: Out<'_, u32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let Some(definition) = loaded_asset::<AudioEventDefinition>(asset) else {
            return value::invalid("asset is not a loaded AudioEventAsset");
        };
        value::write(out, change(|events| events.create(definition).map(|id| id.0)))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_start(id: u32, quantization: u8, beat_multiple: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let quantization = match crate::device::clock::quantization(quantization, beat_multiple) {
            Ok(value) => value,
            Err(status) => return status,
        };
        mutate(|events| events.start(AudioEventId(id), quantization))
    })
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_event_trigger_transition(
    id: u32,
    name: *const u8,
    len: i32,
    late_policy: u8,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let late_policy = match late_policy {
            0 => Some(acacia_audio_mixer::event::TransitionLatePolicy::WaitForReady),
            1 => Some(acacia_audio_mixer::event::TransitionLatePolicy::KeepDeadline),
            u8::MAX => None,
            _ => return value::invalid("unknown transition late policy"),
        };
        // SAFETY: the caller passes `name` as null or readable for `len` bytes,
        // as this export's contract states.
        let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
            Ok(name) => name,
            Err(status) => return status,
        };
        mutate(|events| events.trigger_transition(AudioEventId(id), name, late_policy))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_stop(id: u32, fade_ms: u32, shape: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        mutate(|events| {
            events.stop(
                AudioEventId(id),
                crate::conversions::fade::resolve_fade(fade_ms as f32 / 1000.0, shape)?,
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_key_off(id: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| mutate(|events| events.key_off(AudioEventId(id))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_pause(id: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| mutate(|events| events.pause(AudioEventId(id))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_resume(id: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| mutate(|events| events.resume(AudioEventId(id))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_release(id: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| mutate(|events| events.release(AudioEventId(id))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_is_released(id: u32) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read(|events| {
            Ok(u8::from(
                events.instance(AudioEventId(id)).is_none_or(EventInstance::is_released),
            ))
        })
        .unwrap_or(super::FFI_ERROR_BOOL)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_state(id: u32) -> u8 {
    acacia_scripting_core::abi::guard(|| read(|events| Ok(instance(events, id)?.state() as u8)).unwrap_or(u8::MAX))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_is_runtime_owned(id: u32) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read(|events| Ok(u8::from(instance(events, id)?.is_runtime_owned()))).unwrap_or(super::FFI_ERROR_BOOL)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_volume(id: u32) -> f32 {
    acacia_scripting_core::abi::guard(|| read(|events| Ok(instance(events, id)?.volume())).unwrap_or(f32::NAN))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_volume(id: u32, volume: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| mutate(|events| events.set_volume(AudioEventId(id), volume)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_playback_rate(id: u32) -> f32 {
    acacia_scripting_core::abi::guard(|| read(|events| Ok(instance(events, id)?.playback_rate())).unwrap_or(f32::NAN))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_playback_rate(id: u32, playback_rate: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| mutate(|events| events.set_playback_rate(AudioEventId(id), playback_rate)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_paused(id: u32) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read(|events| Ok(u8::from(instance(events, id)?.paused()))).unwrap_or(super::FFI_ERROR_BOOL)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_timeline_position(id: u32) -> f64 {
    acacia_scripting_core::abi::guard(|| {
        read(|events| Ok(instance(events, id)?.timeline_position())).unwrap_or(f64::NAN)
    })
}

/// Move the event's timeline cursor to `seconds`: a playing event seeks its
/// voices on the next update, one not started yet begins there. Scatterer
/// events have no timeline to move.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_timeline_position(id: u32, seconds: f64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| mutate(|events| events.set_timeline_position(AudioEventId(id), seconds)))
}

/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_event_get_error(id: u32, out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        read(|events| {
            let error = instance(events, id)?.error().unwrap_or("");
            // SAFETY: the caller passes `out` as null or writable for `capacity`
            // bytes, as this export's contract states.
            let out = unsafe { abi::query_out_slice(out, capacity) };
            Ok(value::copy_text(error, out))
        })
        .unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_programmer_clip(id: u32, asset: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let clip = match crate::device::clip::resolve_audio_clip_handle(asset) {
            Ok(clip) => clip,
            Err(status) => return status,
        };
        mutate(|events| events.set_programmer_clip(AudioEventId(id), &clip))
    })
}
