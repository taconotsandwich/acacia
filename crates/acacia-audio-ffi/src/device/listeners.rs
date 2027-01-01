use crate::conversions::{FromFfi, IntoFfi};
use crate::ffi_types::FfiAudioListener;
use acacia_audio_core::engine::RawId as _;
use acacia_ffi_abi::{self as abi, ArgError, In, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;

use super::{status_from_audio_error, voice::with_audio_state_mut};
use crate::value::invalid;
use acacia_audio_core::{AudioError, AudioVoiceId};
use acacia_audio_device::AudioState;
use acacia_audio_spatial::{
    AudioGeometryDimension, spatial::listeners::AudioListener, spatial::listeners::AudioListenerBlend,
    spatial::listeners::AudioListenerSelection, spatial::listeners::ListenerZoneFilter,
};

const EMPTY: FfiAudioListener = FfiAudioListener {
    position_x: 0.0,
    position_y: 0.0,
    position_z: 0.0,
    forward_x: 0.0,
    forward_y: 0.0,
    forward_z: 0.0,
    up_x: 0.0,
    up_y: 0.0,
    up_z: 0.0,
    velocity_x: 0.0,
    velocity_y: 0.0,
    velocity_z: 0.0,
    volume: 0.0,
    weight: 0.0,
    enabled: 0,
};

pub fn selection(mask: u8, blend: u8) -> Result<AudioListenerSelection, AudioError> {
    Ok(AudioListenerSelection {
        mask,
        blend: match blend {
            0 => AudioListenerBlend::Nearest,
            1 => AudioListenerBlend::Weighted,
            _ => {
                return Err(AudioError::InvalidParameter {
                    name: "listener blend",
                    reason: "must be nearest (0) or weighted (1)",
                });
            }
        },
    })
}

/// Sets listener slot `index`; a null `listener` removes it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_set_listener(index: u32, listener: In<'_, FfiAudioListener>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_audio_state_mut(|audio| {
            let listener = listener.copied().map(AudioListener::from_ffi).transpose()?;
            audio.set_listener(index as usize, listener)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_listener(
    index: u32,
    listener: Out<'_, FfiAudioListener>,
    present: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if listener.is_null() {
            return report("listener", ArgError::Null { len: None });
        }
        if present.is_null() {
            return report("present", ArgError::Null { len: None });
        }
        match crate::read_audio(|audio| audio.listener(index as usize))
            .and_then(|result| result.map_err(status_from_audio_error))
        {
            Ok(result) => {
                listener.write(result.map_or(EMPTY, IntoFfi::into_ffi));
                present.write(u8::from(result.is_some()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// # Safety
///
/// `listeners` is null or points to `count` writable listener slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_get_listeners(
    listeners: *mut FfiAudioListener,
    count: u32,
    present: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller's contract makes `listeners` `count` writable slots
        // that nothing else touches during this call.
        let slots = match unsafe { abi::out_slice(listeners, count) } {
            Ok(slots) => slots,
            Err(err) => return report("listeners", err),
        };
        if present.is_null() {
            return report("present", ArgError::Null { len: None });
        }
        if slots.len() != acacia_audio_spatial::spatial::listeners::MAX_LISTENERS {
            return invalid("listener snapshot requires eight values");
        }
        match crate::read_audio(AudioState::listeners) {
            Ok(snapshot) => {
                let mut mask = 0;
                for (index, slot) in slots.iter_mut().enumerate() {
                    let listener = snapshot.get(index).copied();
                    if listener.is_some() {
                        mask |= 1 << index;
                    }
                    slot.write(listener.map_or(EMPTY, IntoFfi::into_ffi));
                }
                present.write(mask);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Limits the zones listener slot `index` hears: those of `dimension`, 2 or 3,
/// on one of `layers`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_set_listener_zone_filter(index: u32, dimension: u8, layers: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let dimension = match dimension {
            2 => AudioGeometryDimension::TwoD,
            3 => AudioGeometryDimension::ThreeD,
            _ => return invalid("zone dimension must be 2 or 3"),
        };
        with_audio_state_mut(|audio| {
            audio.set_listener_zone_filter(index as usize, ListenerZoneFilter { dimension, layers })
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_listener_zone_filter(
    index: u32,
    dimension: Out<'_, u8>,
    layers: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if dimension.is_null() {
            return report("dimension", ArgError::Null { len: None });
        }
        if layers.is_null() {
            return report("layers", ArgError::Null { len: None });
        }
        match crate::read_audio(|audio| audio.get_listener_zone_filter(index as usize))
            .and_then(|result| result.map_err(status_from_audio_error))
        {
            Ok(filter) => {
                dimension.write(match filter.dimension {
                    AudioGeometryDimension::TwoD => 2,
                    AudioGeometryDimension::ThreeD => 3,
                });
                layers.write(filter.layers);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_listeners(voice: u32, mask: u8, blend: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_audio_state_mut(|audio| audio.set_voice_listeners(AudioVoiceId::from_raw(voice), selection(mask, blend)?))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_listeners(voice: u32, mask: Out<'_, u8>, blend: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if mask.is_null() {
            return report("mask", ArgError::Null { len: None });
        }
        if blend.is_null() {
            return report("blend", ArgError::Null { len: None });
        }
        match crate::read_audio(|audio| audio.voice_listeners(AudioVoiceId::from_raw(voice)))
            .and_then(|result| result.map_err(status_from_audio_error))
        {
            Ok(selection) => {
                mask.write(selection.mask);
                blend.write(selection.blend as u8);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg(test)]
#[path = "../tests/device/ffi_listeners.rs"]
pub(crate) mod tests;
