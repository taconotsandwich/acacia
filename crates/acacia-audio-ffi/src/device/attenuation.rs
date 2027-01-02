use super::options::{FfiAudioPlayOptions, PLAY_OPT_ATTENUATION, SourceDefaults};
use crate::ffi_types::FfiAudioAttenuationPoint;
use acacia_audio_core::engine::Validate;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_spatial::AttenuationModelInternal;
use acacia_audio_spatial::spatial::attenuation::{
    AudioAttenuation, AudioAttenuationMode, AudioAttenuationPoint, validate_curve, validate_distances,
};
use acacia_ffi_abi::{self as abi, In};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;
use std::borrow::Cow;

/// Most points one custom attenuation curve may hold.
const MAX_CURVE_POINTS: u32 = 4096;

/// The code of a custom model, whose curve travels beside it.
pub const CUSTOM: u8 = 4;

/// The code `model` has in the C ABI.
pub fn code(model: &AudioAttenuationMode) -> u8 {
    match model {
        AudioAttenuationMode::Linear => 0,
        AudioAttenuationMode::Inverse => 1,
        AudioAttenuationMode::InverseSquared => 2,
        AudioAttenuationMode::Logarithmic => 3,
        _ => CUSTOM,
    }
}

/// The model `code` names, with the curve `custom` gives when it is a custom
/// one.
pub fn from_code(
    code: u8,
    custom: impl FnOnce() -> Vec<AudioAttenuationPoint>,
) -> Result<AudioAttenuationMode, AudioError> {
    Ok(match code {
        0 => AudioAttenuationMode::Linear,
        1 => AudioAttenuationMode::Inverse,
        2 => AudioAttenuationMode::InverseSquared,
        3 => AudioAttenuationMode::Logarithmic,
        CUSTOM => AudioAttenuationMode::Custom { curve: custom() },
        _ => return Err(invalid("model must be in 0..=4")),
    })
}

/// Reads the attenuation curve a call passed beside its other arguments.
///
/// # Safety
///
/// `points` points to `count` readable points, or `count` is 0.
pub unsafe fn curve<'a>(
    points: *const FfiAudioAttenuationPoint,
    count: u32,
) -> Result<&'a [FfiAudioAttenuationPoint], StatusCode> {
    if count > MAX_CURVE_POINTS {
        return Err(super::status_from_audio_error(invalid(
            "custom models accept at most 4096 points",
        )));
    }
    // SAFETY: the caller passes `points` as `count` readable points, or a
    // zero count.
    unsafe { abi::slice(points, count) }.map_err(|err| report("curve_ptr", err))
}
/// Resolves a play call's attenuation, with the storage its custom curve
/// reserves.
///
/// `curve` is read only when `options` sets the attenuation flag. Without
/// it, the attenuation comes from `defaults`, or is the default one for a
/// spatial voice.
pub(crate) fn resolve(
    options: In<'_, FfiAudioPlayOptions>,
    curve: &[FfiAudioAttenuationPoint],
    defaults: Option<&SourceDefaults<'_>>,
    force_spatial: bool,
    memory: &AudioMemory,
) -> Result<(Option<AudioAttenuation>, Option<MemoryReservation>), AudioError> {
    let Some(options) = options.filter(|options| options.flags & PLAY_OPT_ATTENUATION != 0) else {
        return match defaults {
            Some(defaults) => inherited(defaults, memory).map(|(value, storage)| (Some(value), storage)),
            None => Ok((force_spatial.then(AudioAttenuation::default), None)),
        };
    };
    let (attenuation, storage) = explicit(
        options.attenuation_min_distance,
        options.attenuation_max_distance,
        options.attenuation_mode,
        curve,
        memory,
    )?;
    Ok((Some(attenuation), storage))
}

/// The attenuation a source's settings, pending overlay and pending curve
/// give a voice it plays.
fn inherited(
    defaults: &SourceDefaults<'_>,
    memory: &AudioMemory,
) -> Result<(AudioAttenuation, Option<MemoryReservation>), AudioError> {
    let settings = defaults.settings;
    let mut min_distance = settings.min_distance;
    let mut max_distance = settings.max_distance;
    let inherited = defaults.curve.as_deref().unwrap_or(&settings.attenuation_model);
    let mut model = Cow::Borrowed(inherited);
    if let Some(data) = defaults.overlay {
        min_distance = data.min_distance;
        max_distance = data.max_distance;
        model = match data.falloff_model {
            CUSTOM if matches!(inherited, AudioAttenuationMode::Custom { .. }) => model,
            code => Cow::Owned(from_code(code, Vec::new)?),
        };
    }
    model.validate()?;
    let storage = reserve(model.copy_storage_bytes(), memory)?;
    Ok((
        AudioAttenuation::default()
            .with_min_distance(min_distance)
            .with_max_distance(max_distance)
            .with_model(model.into_owned()),
        storage,
    ))
}

/// Validates and copies an attenuation a script passed, reserving its
/// custom curve's storage before the copy.
pub fn explicit(
    min_distance: f32,
    max_distance: f32,
    mode: u8,
    curve: &[FfiAudioAttenuationPoint],
    memory: &AudioMemory,
) -> Result<(AudioAttenuation, Option<MemoryReservation>), AudioError> {
    validate_distances(min_distance, max_distance)?;
    if mode != CUSTOM && !curve.is_empty() {
        return Err(invalid("built-in models accept no points"));
    }
    let mut storage = None;
    if mode == CUSTOM {
        validate_curve(curve.iter().map(|point| (point.distance, point.gain)))?;
        storage = reserve(std::mem::size_of_val(curve), memory)?;
    }
    let model = from_code(mode, || {
        curve
            .iter()
            .map(|&FfiAudioAttenuationPoint { distance, gain }| AudioAttenuationPoint { distance, gain })
            .collect()
    })?;
    let attenuation = AudioAttenuation::default()
        .with_min_distance(min_distance)
        .with_max_distance(max_distance)
        .with_model(model);
    Ok((attenuation, storage))
}

pub(crate) fn reserve(bytes: usize, memory: &AudioMemory) -> Result<Option<MemoryReservation>, AudioError> {
    (bytes != 0)
        .then(|| memory.reserve(AudioMemoryCategory::Dsp, bytes as u64))
        .transpose()
}

pub(crate) fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "attenuation",
        reason,
    }
}

#[cfg(test)]
#[path = "../tests/device/ffi/attenuation.rs"]
pub(crate) mod tests;
