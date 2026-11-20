use acacia_scripting_core::abi::{self, ArgError, In, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::ffi::access::read_resource;
use acacia_scripting_core::{FfiAudioListener, StatusCode};

use super::{status_from_audio_error, value::invalid, voice::with_audio_state_mut};
use crate::{AudioError, AudioListener, AudioState, ListenerBlend, ListenerSelection, VoiceId};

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

pub(super) fn selection(mask: u8, blend: u8) -> Result<ListenerSelection, AudioError> {
    Ok(ListenerSelection {
        mask,
        blend: match blend {
            0 => ListenerBlend::Nearest,
            1 => ListenerBlend::Weighted,
            _ => {
                return Err(AudioError::InvalidParameter {
                    name: "listener blend",
                    reason: "must be nearest (0) or weighted (1)",
                });
            }
        },
    })
}

impl From<AudioListener> for FfiAudioListener {
    fn from(listener: AudioListener) -> Self {
        let state = listener.state;
        Self {
            position_x: state.position.x,
            position_y: state.position.y,
            position_z: state.position.z,
            forward_x: state.forward.x,
            forward_y: state.forward.y,
            forward_z: state.forward.z,
            up_x: state.up.x,
            up_y: state.up.y,
            up_z: state.up.z,
            velocity_x: state.velocity.x,
            velocity_y: state.velocity.y,
            velocity_z: state.velocity.z,
            volume: listener.volume,
            weight: listener.weight,
            enabled: u8::from(listener.enabled),
        }
    }
}

impl TryFrom<FfiAudioListener> for AudioListener {
    type Error = AudioError;
    fn try_from(value: FfiAudioListener) -> Result<Self, Self::Error> {
        if value.enabled > 1 {
            return Err(AudioError::InvalidParameter {
                name: "listener enabled",
                reason: "must be zero or one",
            });
        }
        let listener = Self {
            state: crate::ListenerState {
                position: glam::Vec3::new(value.position_x, value.position_y, value.position_z),
                forward: glam::Vec3::new(value.forward_x, value.forward_y, value.forward_z),
                up: glam::Vec3::new(value.up_x, value.up_y, value.up_z),
                velocity: glam::Vec3::new(value.velocity_x, value.velocity_y, value.velocity_z),
            },
            volume: value.volume,
            weight: value.weight,
            enabled: value.enabled != 0,
        };
        listener.validate()?;
        Ok(listener)
    }
}

/// Sets listener slot `index`; a null `listener` removes it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_set_listener(
    index: u32,
    listener: In<'_, FfiAudioListener>,
) -> StatusCode {
    with_audio_state_mut(|audio| {
        let listener = listener.copied().map(AudioListener::try_from).transpose()?;
        audio.set_listener(index as usize, listener)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_listener(
    index: u32,
    listener: Out<'_, FfiAudioListener>,
    present: Out<'_, u8>,
) -> StatusCode {
    if listener.is_null() {
        return report("listener", ArgError::Null { len: None });
    }
    if present.is_null() {
        return report("present", ArgError::Null { len: None });
    }
    match read_resource::<AudioState, _>(|audio| audio.listener(index as usize))
        .and_then(|result| result.map_err(status_from_audio_error))
    {
        Ok(result) => {
            listener.write(result.map_or(EMPTY, FfiAudioListener::from));
            present.write(u8::from(result.is_some()));
            StatusCode::Ok
        }
        Err(status) => status,
    }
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
    // SAFETY: the caller's contract makes `listeners` `count` writable slots
    // that nothing else touches during this call.
    let slots = match unsafe { abi::out_slice(listeners, count) } {
        Ok(slots) => slots,
        Err(err) => return report("listeners", err),
    };
    if present.is_null() {
        return report("present", ArgError::Null { len: None });
    }
    if slots.len() != crate::MAX_LISTENERS {
        return invalid("listener snapshot requires eight values");
    }
    match read_resource::<AudioState, _>(AudioState::listeners) {
        Ok(snapshot) => {
            let mut mask = 0;
            for (index, slot) in slots.iter_mut().enumerate() {
                let listener = snapshot.get(index).copied();
                if listener.is_some() {
                    mask |= 1 << index;
                }
                slot.write(listener.map_or(EMPTY, FfiAudioListener::from));
            }
            present.write(mask);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_listeners(voice: u32, mask: u8, blend: u8) -> StatusCode {
    with_audio_state_mut(|audio| audio.set_voice_listeners(VoiceId(voice), selection(mask, blend)?))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_listeners(
    voice: u32,
    mask: Out<'_, u8>,
    blend: Out<'_, u8>,
) -> StatusCode {
    if mask.is_null() {
        return report("mask", ArgError::Null { len: None });
    }
    if blend.is_null() {
        return report("blend", ArgError::Null { len: None });
    }
    match read_resource::<AudioState, _>(|audio| audio.voice_listeners(VoiceId(voice)))
        .and_then(|result| result.map_err(status_from_audio_error))
    {
        Ok(selection) => {
            mask.write(selection.mask);
            blend.write(selection.blend as u8);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

#[cfg(test)]
#[path = "../tests/ffi_listeners.rs"]
mod tests;
