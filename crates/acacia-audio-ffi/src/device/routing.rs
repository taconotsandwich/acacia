use super::mixer;
use crate::ffi_types::FfiAudioSidechain;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::{AudioBusId, AudioError};
use acacia_audio_mixer_control::control::Sidechain;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_ffi_abi::{In, required};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;

pub fn tap(value: u8) -> Result<AudioSendTap, AudioError> {
    match value {
        0 => Ok(AudioSendTap::PostFader),
        1 => Ok(AudioSendTap::PreFader),
        _ => Err(AudioError::InvalidParameter {
            name: "send tap",
            reason: "pre-fader must be 0 or 1",
        }),
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_send(voice: u32, target: u32, level: f32, pre_fader: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        super::voice::with_audio_state_mut(|state| {
            state.set_send(
                acacia_audio_core::AudioVoiceId(voice),
                AudioBusId(target),
                level,
                tap(pre_fader)?,
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_send(voice: u32, target: u32, pre_fader: u8) -> f32 {
    acacia_ffi_abi::guard(|| {
        let result = crate::read_audio_optional(|state| {
            state.send_level(
                acacia_audio_core::AudioVoiceId(voice),
                AudioBusId(target),
                tap(pre_fader)?,
            )
        });
        match result {
            Some(Some(Ok(level))) => level,
            Some(Some(Err(error))) => {
                super::status_from_audio_error(error);
                f32::NAN
            }
            _ => {
                acacia_scripting_core::error_buffer::set_last_error("AudioState resource or world not found");
                f32::NAN
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_remove_send(voice: u32, target: u32, pre_fader: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        super::voice::with_audio_state_mut(|state| {
            state.remove_send(
                acacia_audio_core::AudioVoiceId(voice),
                AudioBusId(target),
                tap(pre_fader)?,
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_set_send(source: u32, target: u32, level: f32, pre_fader: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        mixer::mutate(|mixer| mixer.set_send(AudioBusId(source), AudioBusId(target), level, tap(pre_fader)?))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_send(source: u32, target: u32, pre_fader: u8) -> f32 {
    acacia_ffi_abi::guard(|| {
        mixer::read(|mixer| {
            let tap = tap(pre_fader)?;
            for id in [source, target] {
                if mixer.bus(AudioBusId(id)).is_none() {
                    return Err(AudioError::InvalidBus(id.to_string()));
                }
            }
            Ok(mixer
                .send_level(AudioBusId(source), AudioBusId(target), tap)
                .unwrap_or(0.0))
        })
        .unwrap_or(f32::NAN)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_remove_send(source: u32, target: u32, pre_fader: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        mixer::mutate(|mixer| mixer.remove_send(AudioBusId(source), AudioBusId(target), tap(pre_fader)?))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_set_sidechain(
    bus: u32,
    key: u32,
    settings: In<'_, FfiAudioSidechain>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let settings = match required(settings) {
            Ok(settings) => *settings,
            Err(err) => return report("settings", err),
        };
        mixer::mutate(|mixer| {
            mixer.set_sidechain(
                AudioBusId(bus),
                AudioBusId(key),
                Sidechain {
                    threshold_db: settings.threshold_db,
                    ratio: settings.ratio,
                    attack_seconds: settings.attack_seconds,
                    release_seconds: settings.release_seconds,
                },
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_clear_sidechain(bus: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| mixer::mutate(|mixer| mixer.clear_sidechain(AudioBusId(bus))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_reverb_level(voice: u32, level: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        super::voice::with_audio_state_mut(|audio| {
            audio.set_reverb_level(acacia_audio_core::AudioVoiceId(voice), level)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_reverb_level(voice: u32, level: acacia_ffi_abi::Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if level.is_null() {
            return report("level", acacia_ffi_abi::ArgError::Null { len: None });
        }
        crate::value::write(
            level,
            crate::read_audio(|audio| audio.voice_reverb_level(acacia_audio_core::AudioVoiceId(voice)))
                .and_then(|result| result.map_err(super::status_from_audio_error)),
        )
    })
}
