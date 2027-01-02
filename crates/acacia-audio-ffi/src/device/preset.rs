use crate::ffi_types::FfiAudioPreset;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal;
use acacia_ffi_abi::{self as abi, In};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;

pub mod resolve;
pub use resolve::PresetInput;

/// Checks the preset a play call passed beside its options, if any. The
/// budgeted copy happens later, once the call holds the audio memory.
///
/// # Safety
///
/// The contract of [`PresetInput::new`] for `'a` when `preset` is not null.
pub unsafe fn optional<'a>(preset: In<'a, FfiAudioPreset>) -> Result<Option<PresetInput<'a>>, StatusCode> {
    let Some(preset) = preset else {
        return Ok(None);
    };
    // SAFETY: the caller upholds the contract of `PresetInput::new`.
    unsafe { PresetInput::new(preset) }
        .map(Some)
        .map_err(super::status_from_audio_error)
}

/// Checks the preset an apply call passed.
///
/// # Safety
///
/// The contract of [`PresetInput::new`] for `'a` when `preset` is not null.
unsafe fn required<'a>(preset: In<'a, FfiAudioPreset>) -> Result<PresetInput<'a>, StatusCode> {
    let preset = abi::required(preset).map_err(|err| report("preset", err))?;
    // SAFETY: the caller upholds the contract of `PresetInput::new`.
    unsafe { PresetInput::new(preset) }.map_err(super::status_from_audio_error)
}

/// Replace a voice's effects and sends with one preset.
///
/// # Safety
///
/// The preset's nested arrays are null or point to readable storage for their
/// declared counts, which stays valid for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_voice_apply_preset(voice: u32, preset: In<'_, FfiAudioPreset>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes the preset's arrays as this export's contract
        // states.
        let preset = match unsafe { required(preset) } {
            Ok(preset) => preset,
            Err(status) => return status,
        };
        super::voice::with_audio_state_mut(|state| {
            let (preset, _storage) = preset.resolve(&state.memory())?;
            state.apply_preset(AudioVoiceId::from_raw(voice), &preset)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_preset_load_state(voice: u32) -> i32 {
    acacia_ffi_abi::guard(|| {
        load_code(acacia_audio_clock::AudioEffectTargetKind::Voice(
            AudioVoiceId::from_raw(voice),
        ))
    })
}

fn load_code(target: acacia_audio_clock::AudioEffectTargetKind) -> i32 {
    use acacia_audio_mixer_control::control::AudioEffectLoadState;
    read_load(target, |state| match state {
        AudioEffectLoadState::Ready => 0,
        AudioEffectLoadState::NeedsImpulse => 1,
        AudioEffectLoadState::Loading => 2,
        AudioEffectLoadState::Failed(_) => 3,
    })
    .unwrap_or(-1)
}

/// # Safety
/// `out` must be null or writable for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_voice_get_preset_error(voice: u32, out: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        unsafe {
            load_error(
                acacia_audio_clock::AudioEffectTargetKind::Voice(AudioVoiceId::from_raw(voice)),
                out,
                capacity,
            )
        }
    })
}

/// Copies the target's preset load error into `out`.
///
/// # Safety
/// `out` must be null or writable for `capacity` bytes.
unsafe fn load_error(target: acacia_audio_clock::AudioEffectTargetKind, out: *mut u8, capacity: i32) -> i32 {
    read_load(target, |state| {
        let message = match state {
            acacia_audio_mixer_control::control::AudioEffectLoadState::Failed(message) => message.as_ref(),
            _ => "",
        };
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        crate::value::copy_text(message, out)
    })
    .unwrap_or(-1)
}

fn read_load<T>(
    target: acacia_audio_clock::AudioEffectTargetKind,
    read: impl FnOnce(&acacia_audio_mixer_control::control::AudioEffectLoadState) -> T,
) -> Option<T> {
    use acacia_scripting_core::ffi::access::read_resource_optional;
    let value = match target {
        acacia_audio_clock::AudioEffectTargetKind::Voice(voice) => {
            crate::read_audio_optional(|audio| audio.preset_load_state(voice).map(read))
        }
        acacia_audio_clock::AudioEffectTargetKind::Bus(bus) => {
            read_resource_optional::<acacia_audio_device::AudioMixer, _>(|mixer| mixer.preset_load_state(bus).map(read))
        }
    }
    .flatten()
    .flatten();
    if value.is_none() {
        acacia_scripting_core::error_buffer::set_last_error("audio preset state is unavailable");
    }
    value
}

/// Replace a bus's effects and sends with one preset.
///
/// # Safety
///
/// The preset's nested arrays are null or point to readable storage for their
/// declared counts, which stays valid for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bus_apply_preset(bus: u32, preset: In<'_, FfiAudioPreset>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes the preset's arrays as this export's contract
        // states.
        let preset = match unsafe { required(preset) } {
            Ok(preset) => preset,
            Err(status) => return status,
        };
        super::mixer::mutate(|mixer| {
            let (preset, _storage) = preset.resolve(mixer.memory())?;
            mixer.apply_preset(acacia_audio_core::AudioBusId::from_raw(bus), &preset)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_preset_load_state(bus: u32) -> i32 {
    acacia_ffi_abi::guard(|| {
        load_code(acacia_audio_clock::AudioEffectTargetKind::Bus(
            acacia_audio_core::AudioBusId::from_raw(bus),
        ))
    })
}

/// # Safety
/// `out` must be null or writable for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bus_get_preset_error(bus: u32, out: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        unsafe {
            load_error(
                acacia_audio_clock::AudioEffectTargetKind::Bus(acacia_audio_core::AudioBusId::from_raw(bus)),
                out,
                capacity,
            )
        }
    })
}
