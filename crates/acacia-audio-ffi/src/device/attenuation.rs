use super::options::{FfiAudioPlayOptions, PLAY_OPT_ATTENUATION, SourceDefaults};
use crate::ffi_types::FfiAudioAttenuationPoint;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_spatial::AttenuationModelInternal;
use acacia_audio_spatial::spatial::attenuation::{AudioAttenuation, AudioAttenuationMode, AudioAttenuationPoint};
use acacia_ffi_abi::{self as abi, In};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;
use std::borrow::Cow;

/// Most points one custom attenuation curve may hold.
const MAX_CURVE_POINTS: u32 = 4096;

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
            0 => Cow::Owned(AudioAttenuationMode::Linear),
            1 => Cow::Owned(AudioAttenuationMode::Inverse),
            2 => Cow::Owned(AudioAttenuationMode::InverseSquared),
            3 => Cow::Owned(AudioAttenuationMode::Logarithmic),
            4 if matches!(inherited, AudioAttenuationMode::Custom { .. }) => model,
            4 => Cow::Owned(AudioAttenuationMode::Custom { curve: Vec::new() }),
            _ => return Err(invalid("model must be in 0..=4")),
        };
    }
    if let AudioAttenuationMode::Custom { curve } = model.as_ref() {
        validate_curve(curve.iter().map(|point| (point.distance, point.gain)))?;
    }
    let storage = reserve(model.copy_storage_bytes(), memory)?;
    Ok((
        AudioAttenuation {
            min_distance,
            max_distance,
            model: model.into_owned(),
        },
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
    if !min_distance.is_finite() || min_distance <= 0.0 || !max_distance.is_finite() || max_distance <= min_distance {
        return Err(invalid("distances must be finite with 0 < min < max"));
    }
    if mode != 4 && !curve.is_empty() {
        return Err(invalid("built-in models accept no points"));
    }
    let mut storage = None;
    let model = match mode {
        0 => AudioAttenuationMode::Linear,
        1 => AudioAttenuationMode::Inverse,
        2 => AudioAttenuationMode::InverseSquared,
        3 => AudioAttenuationMode::Logarithmic,
        4 => {
            validate_curve(curve.iter().map(|point| (point.distance, point.gain)))?;
            storage = reserve(curve.len() * size_of::<AudioAttenuationPoint>(), memory)?;
            AudioAttenuationMode::Custom {
                curve: curve
                    .iter()
                    .map(|&FfiAudioAttenuationPoint { distance, gain }| AudioAttenuationPoint { distance, gain })
                    .collect(),
            }
        }
        _ => return Err(invalid("model must be in 0..=4")),
    };
    Ok((
        AudioAttenuation {
            min_distance,
            max_distance,
            model,
        },
        storage,
    ))
}
pub(crate) fn reserve(bytes: usize, memory: &AudioMemory) -> Result<Option<MemoryReservation>, AudioError> {
    (bytes != 0)
        .then(|| memory.reserve(AudioMemoryCategory::Dsp, bytes as u64))
        .transpose()
}

fn validate_curve(points: impl Iterator<Item = (f32, f32)>) -> Result<(), AudioError> {
    let mut previous = -1.0;
    for (distance, gain) in points {
        if !distance.is_finite()
            || distance < 0.0
            || distance <= previous
            || !gain.is_finite()
            || !(0.0..=1.0).contains(&gain)
        {
            return Err(invalid(
                "points require finite, increasing non-negative distances and gains in 0..=1",
            ));
        }
        previous = distance;
    }
    Ok(())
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
