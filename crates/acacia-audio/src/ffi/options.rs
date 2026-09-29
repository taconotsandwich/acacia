use crate::{Attenuation, AttenuationModel, AudioSourceSettings, Fade, PlayOptions};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, In};
use acacia_scripting_core::error_buffer::report;

const PLAY_OPT_BUS: u32 = 1 << 0;
const PLAY_OPT_VOLUME: u32 = 1 << 1;
const PLAY_OPT_PLAYBACK_RATE: u32 = 1 << 2;
const PLAY_OPT_PAN: u32 = 1 << 3;
const PLAY_OPT_START_TIME: u32 = 1 << 4;
const PLAY_OPT_LOOP: u32 = 1 << 5;
const PLAY_OPT_PRIORITY: u32 = 1 << 6;
const PLAY_OPT_FADE_IN: u32 = 1 << 7;
const PLAY_OPT_ATTENUATION: u32 = 1 << 8;
const PLAY_OPT_CONE: u32 = 1 << 9;
const PLAY_OPT_OCCLUSION: u32 = 1 << 10;
const PLAY_OPT_START_SAMPLE: u32 = 1 << 11;
const PLAY_OPT_MUSICAL_START: u32 = 1 << 16;
const PLAY_OPT_SPATIALIZER: u32 = 1 << 12;
const PLAY_OPT_IGNORE_CLIP_MARKERS: u32 = 1 << 13;
const PLAY_OPT_LOOP_REGION: u32 = 1 << 14;
const PLAY_OPT_TIME_STRETCH: u32 = 1 << 15;
const PLAY_OPT_LISTENERS: u32 = 1 << 17;

/// Most marker positions one play call may pass.
const MAX_MARKER_POSITIONS: u32 = 4096;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FfiAudioPlayOptions {
    pub flags: u32,
    pub bus_id: u32,
    pub volume: f32,
    pub playback_rate: f32,
    pub pan: f32,
    pub start_time: f32,
    pub loop_enabled: u8,
    pub priority: u8,
    pub attenuation_mode: u8,
    pub fade_in_shape: u8,
    pub fade_in_seconds: f32,
    pub attenuation_min_distance: f32,
    pub attenuation_max_distance: f32,
    pub cone_inner_angle: f32,
    pub cone_outer_angle: f32,
    pub cone_outer_gain: f32,
    pub cone_forward_x: f32,
    pub cone_forward_y: f32,
    pub cone_forward_z: f32,
    pub occlusion: f32,
    pub obstruction: f32,
    pub start_sample: u64,
    pub loop_start: u64,
    pub loop_end: u64,
    pub tempo: f32,
    pub transpose_semitones: f32,
    pub time_stretch_quality: u8,
    pub listener_mask: u8,
    pub listener_blend: u8,
}

/// Reads the marker positions a play call passed beside its options.
///
/// # Safety
///
/// `positions` points to `count` readable floats, or `count` is 0.
pub(crate) unsafe fn marker_positions<'a>(
    positions: *const f32,
    count: u32,
) -> Result<&'a [f32], StatusCode> {
    if count > MAX_MARKER_POSITIONS {
        return Err(super::status_from_audio_error(
            crate::AudioError::InvalidParameter {
                name: "marker positions",
                reason: "requires at most 4096 readable positions",
            },
        ));
    }
    // SAFETY: the caller passes `positions` as `count` readable floats, or a
    // zero count.
    unsafe { abi::slice(positions, count) }.map_err(|err| report("marker_positions", err))
}

/// Resolves the play options a script passed over `defaults`.
///
/// `spatializer` holds the name bytes the play call passed beside `options`.
/// They are read only when `options` sets the spatializer flag. `preset` is
/// the voice preset the play call passed beside `options`, if any, and
/// `markers` the marker positions it passed, which replace the clip's cues
/// when there are any. `concurrency` holds the groups it passed,
/// `mix_matrix` the channel matrix and `ambisonic` the soundfield settings,
/// if any.
#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_play_options(
    options: In<'_, FfiAudioPlayOptions>,
    spatializer: &[u8],
    preset: Option<crate::VoicePreset>,
    markers: &[f32],
    concurrency: crate::ConcurrencyOptions,
    mix_matrix: Option<crate::ChannelMixMatrix>,
    ambisonic: In<'_, acacia_scripting_core::FfiAudioAmbisonicOptions>,
    defaults: Option<&AudioSourceSettings>,
    force_spatial: bool,
) -> Result<PlayOptions, crate::AudioError> {
    let mut resolved = PlayOptions::default();
    if let Some(defaults) = defaults {
        resolved.listeners = defaults.listeners;
        resolved.bus = defaults.bus;
        resolved.volume = defaults.volume;
        resolved.playback_rate = defaults.playback_rate;
        resolved.time_stretch = defaults.time_stretch;
        resolved.pan = defaults.pan;
        resolved.cone = defaults.cone;
        resolved.occlusion = defaults.occlusion;
        resolved.looping = defaults.loop_enabled;
        resolved.attenuation = Some(Attenuation {
            min_distance: defaults.min_distance,
            max_distance: defaults.max_distance,
            model: defaults.attenuation_model.clone(),
        });
    } else if force_spatial {
        resolved.attenuation = Some(Attenuation {
            min_distance: 1.0,
            max_distance: 100.0,
            model: AttenuationModel::InverseSquared,
        });
    }

    resolved.preset = preset;
    resolved.concurrency = concurrency;
    resolved.mix_matrix = mix_matrix;
    resolved.ambisonic = super::ambisonics::resolve(ambisonic)?;
    if markers
        .iter()
        .any(|position| !position.is_finite() || *position < 0.0)
    {
        return Err(crate::AudioError::InvalidParameter {
            name: "marker positions",
            reason: "must be finite and non-negative",
        });
    }
    resolved.marker_positions = markers.to_vec();
    let Some(&ffi) = options else {
        return Ok(resolved);
    };
    if ffi.flags & PLAY_OPT_LISTENERS != 0 {
        resolved.listeners = super::listeners::selection(ffi.listener_mask, ffi.listener_blend)?;
    }
    if ffi.flags & PLAY_OPT_TIME_STRETCH != 0 {
        resolved.time_stretch = crate::TimeStretchOptions {
            tempo: ffi.tempo,
            transpose_semitones: ffi.transpose_semitones,
            quality: crate::TimeStretchQuality::try_from(ffi.time_stretch_quality)?,
        };
        resolved.time_stretch.validate()?;
    }
    resolved.use_clip_markers = ffi.flags & PLAY_OPT_IGNORE_CLIP_MARKERS == 0;
    if ffi.flags & PLAY_OPT_LOOP_REGION != 0 {
        if ffi.loop_start >= ffi.loop_end {
            return Err(crate::AudioError::InvalidParameter {
                name: "loop region",
                reason: "must be non-empty",
            });
        }
        resolved.loop_region = Some(ffi.loop_start..ffi.loop_end);
    }
    if ffi.flags & PLAY_OPT_BUS != 0 {
        resolved.bus = crate::BusId(ffi.bus_id);
    }
    if ffi.flags & PLAY_OPT_VOLUME != 0 {
        resolved.volume = ffi.volume;
    }
    if ffi.flags & PLAY_OPT_PLAYBACK_RATE != 0 {
        resolved.playback_rate = ffi.playback_rate;
    }
    if ffi.flags & PLAY_OPT_PAN != 0 {
        resolved.pan = ffi.pan;
    }
    if ffi.flags & PLAY_OPT_LOOP != 0 {
        resolved.looping = ffi.loop_enabled != 0;
    }
    if ffi.flags & PLAY_OPT_PRIORITY != 0 {
        resolved.priority = ffi.priority;
    }
    if ffi.flags & PLAY_OPT_START_TIME != 0 && ffi.start_time.is_finite() && ffi.start_time > 0.0 {
        resolved.start_seconds = ffi.start_time;
    }
    if ffi.flags & PLAY_OPT_ATTENUATION != 0 {
        let min_distance = if ffi.attenuation_min_distance > 0.0 {
            ffi.attenuation_min_distance
        } else {
            1.0
        };
        let max_distance = if ffi.attenuation_max_distance > min_distance {
            ffi.attenuation_max_distance
        } else {
            100.0
        };
        resolved.attenuation = Some(Attenuation {
            min_distance,
            max_distance,
            model: attenuation_model_from_u8(ffi.attenuation_mode),
        });
    }
    if ffi.flags & PLAY_OPT_FADE_IN != 0 {
        resolved.fade_in = resolve_fade(ffi.fade_in_seconds, ffi.fade_in_shape)?;
    }

    if ffi.flags & PLAY_OPT_CONE != 0 {
        let cone = crate::DirectionalCone {
            inner_angle: ffi.cone_inner_angle,
            outer_angle: ffi.cone_outer_angle,
            outer_gain: ffi.cone_outer_gain,
            forward: glam::Vec3::new(ffi.cone_forward_x, ffi.cone_forward_y, ffi.cone_forward_z),
        };
        cone.validate()?;
        resolved.cone = Some(cone);
    }
    if ffi.flags & PLAY_OPT_OCCLUSION != 0 {
        let occlusion = crate::OcclusionParams {
            occlusion: ffi.occlusion,
            obstruction: ffi.obstruction,
        };
        occlusion.validate()?;
        resolved.occlusion = occlusion;
    }
    if ffi.flags & PLAY_OPT_MUSICAL_START != 0 && ffi.flags & PLAY_OPT_START_SAMPLE == 0 {
        return Err(crate::AudioError::InvalidParameter {
            name: "start time",
            reason: "musical kind requires a start value",
        });
    }
    if ffi.flags & PLAY_OPT_START_SAMPLE != 0 {
        resolved.start_at = Some(super::schedule::resolve(
            u8::from(ffi.flags & PLAY_OPT_MUSICAL_START != 0),
            ffi.start_sample,
        )?);
    }
    if ffi.flags & PLAY_OPT_SPATIALIZER != 0 {
        let invalid = || crate::AudioError::InvalidParameter {
            name: "spatializer",
            reason: "must be a non-empty UTF-8 name of at most 256 bytes",
        };
        if !(1..=256).contains(&spatializer.len()) {
            return Err(invalid());
        }
        let name = std::str::from_utf8(spatializer).map_err(|_| invalid())?;
        if name.trim().is_empty() {
            return Err(invalid());
        }
        resolved.spatializer = Some(name.to_owned());
    }
    Ok(resolved)
}

pub(super) fn resolve_fade(seconds: f32, shape: u8) -> Result<Fade, crate::AudioError> {
    let shape = match shape {
        0 => crate::FadeShape::Linear,
        1 => crate::FadeShape::EaseIn,
        2 => crate::FadeShape::EaseOut,
        3 => crate::FadeShape::SCurve,
        _ => {
            return Err(crate::AudioError::InvalidParameter {
                name: "fade shape",
                reason: "must be in 0..=3",
            });
        }
    };
    let fade = Fade { seconds, shape };
    fade.validate()?;
    Ok(fade)
}

fn attenuation_model_from_u8(value: u8) -> AttenuationModel {
    match value {
        0 => AttenuationModel::Linear,
        1 => AttenuationModel::Inverse,
        2 => AttenuationModel::InverseSquared,
        3 => AttenuationModel::Logarithmic,
        _ => AttenuationModel::InverseSquared,
    }
}

#[cfg(test)]
#[path = "../tests/ffi/options/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/ffi/options/spatializer_tests/mod.rs"]
mod spatializer_tests;
