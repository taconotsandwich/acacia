use acacia_audio_mixer::components::AudioSourceSettings;
use acacia_audio_mixer::ffi::options::resolve_fade;
use acacia_audio_mixer::state::options::PlayOptions;

use acacia_scripting_core::abi::{self, In};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{FfiAudioAttenuationPoint, StatusCode};

const PLAY_OPT_BUS: u32 = 1 << 0;
const PLAY_OPT_VOLUME: u32 = 1 << 1;
const PLAY_OPT_PLAYBACK_RATE: u32 = 1 << 2;
const PLAY_OPT_PAN: u32 = 1 << 3;
const PLAY_OPT_START_TIME: u32 = 1 << 4;
const PLAY_OPT_LOOP: u32 = 1 << 5;
const PLAY_OPT_PRIORITY: u32 = 1 << 6;
const PLAY_OPT_FADE_IN: u32 = 1 << 7;
test_access! {
pub(super) const PLAY_OPT_ATTENUATION: u32 = 1 << 8;
}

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
pub unsafe fn marker_positions<'a>(
    positions: *const f32,
    count: u32,
) -> Result<&'a [f32], StatusCode> {
    if count > MAX_MARKER_POSITIONS {
        return Err(super::status_from_audio_error(
            acacia_audio_core::AudioError::InvalidParameter {
                name: "marker positions",
                reason: "requires at most 4096 readable positions",
            },
        ));
    }
    // SAFETY: the caller passes `positions` as `count` readable floats, or a
    // zero count.
    unsafe { abi::slice(positions, count) }.map_err(|err| report("marker_positions", err))
}

/// Play options resolved for one voice, with the storage their attenuation
/// curve reserves until the voice is prepared.
pub struct ResolvedPlayOptions {
    options: PlayOptions,
    _attenuation_storage: Option<acacia_audio_core::memory::MemoryReservation>,
    _preset_storage: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl std::ops::Deref for ResolvedPlayOptions {
    type Target = PlayOptions;
    fn deref(&self) -> &Self::Target {
        &self.options
    }
}

impl std::ops::DerefMut for ResolvedPlayOptions {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.options
    }
}

/// What a source passes to the voices it plays: its settings, plus the
/// overlay and curve a deferred script edit has not applied yet.
pub struct SourceDefaults<'a> {
    pub settings: &'a AudioSourceSettings,
    pub overlay: Option<acacia_scripting_core::FfiAudioSource>,
    pub curve: Option<acacia_audio_spatial::spatial::PreparedAttenuation>,
}

impl<'a> From<&'a AudioSourceSettings> for SourceDefaults<'a> {
    fn from(settings: &'a AudioSourceSettings) -> Self {
        Self {
            settings,
            overlay: None,
            curve: None,
        }
    }
}

/// Resolves the play options a script passed over `defaults`.
///
/// `spatializer` holds the name bytes the play call passed beside `options`.
/// They are read only when `options` sets the spatializer flag. `preset` is
/// the checked voice preset the play call passed beside `options`, if any,
/// and `markers` the marker positions it passed, which replace the clip's
/// cues when there are any. `concurrency` holds the groups it passed,
/// `mix_matrix` the channel matrix and `ambisonic` the soundfield settings,
/// if any. `curve` holds the custom attenuation points, read only when
/// `options` sets the attenuation flag; `memory` admits their copy and the
/// preset's.
#[allow(clippy::too_many_arguments)]
pub fn resolve_play_options(
    options: In<'_, FfiAudioPlayOptions>,
    spatializer: &[u8],
    preset: Option<super::preset::PresetInput<'_>>,
    markers: &[f32],
    concurrency: acacia_audio_core::ConcurrencyOptions,
    mix_matrix: Option<acacia_audio_core::ChannelMixMatrix>,
    ambisonic: In<'_, acacia_scripting_core::FfiAudioAmbisonicOptions>,
    curve: &[FfiAudioAttenuationPoint],
    defaults: Option<SourceDefaults<'_>>,
    force_spatial: bool,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<ResolvedPlayOptions, acacia_audio_core::AudioError> {
    let (attenuation, storage) =
        super::attenuation::resolve(options, curve, defaults.as_ref(), force_spatial, memory)?;
    let mut resolved = ResolvedPlayOptions {
        options: PlayOptions {
            attenuation,
            ..Default::default()
        },
        _attenuation_storage: storage,
        _preset_storage: None,
    };
    if let Some(defaults) = defaults {
        let overlay = defaults.overlay;
        let defaults = defaults.settings;
        resolved.listeners = defaults.listeners;
        resolved.bus = defaults.bus;
        resolved.volume = defaults.volume;
        resolved.playback_rate = defaults.playback_rate;
        resolved.time_stretch = defaults.time_stretch;
        resolved.pan = defaults.pan;
        resolved.cone = defaults.cone;
        resolved.occlusion = defaults.occlusion;
        resolved.looping = defaults.loop_enabled;
        if let Some(data) = overlay {
            resolved.listeners =
                super::listeners::selection(data.listener_mask, data.listener_blend)?;
            resolved.bus = acacia_audio_core::BusId(data.bus_id);
            resolved.volume = data.volume;
            resolved.playback_rate = data.playback_rate;
            resolved.time_stretch = acacia_audio_voice::voice::time_stretch::TimeStretchOptions {
                tempo: data.tempo,
                transpose_semitones: data.transpose_semitones,
                quality: acacia_audio_voice::voice::time_stretch::TimeStretchQuality::try_from(
                    data.time_stretch_quality,
                )?,
            };
            resolved.pan = data.pan;
            resolved.cone = (data.cone_enabled != 0).then_some(
                acacia_audio_spatial::spatial::cone::DirectionalCone {
                    inner_angle: data.cone_inner_angle,
                    outer_angle: data.cone_outer_angle,
                    outer_gain: data.cone_outer_gain,
                    forward: glam::Vec3::Z,
                },
            );
            resolved.occlusion = acacia_audio_spatial::spatial::occlusion::OcclusionParams {
                occlusion: data.occlusion,
                obstruction: data.obstruction,
            };
            resolved.looping = data.loop_enabled != 0;
        }
    }

    if let Some(preset) = preset {
        let (preset, storage) = preset.resolve(memory)?;
        resolved.preset = Some(preset);
        resolved._preset_storage = Some(storage);
    }
    resolved.concurrency = concurrency;
    resolved.mix_matrix = mix_matrix;
    resolved.ambisonic = super::ambisonics::resolve(ambisonic)?;
    if markers
        .iter()
        .any(|position| !position.is_finite() || *position < 0.0)
    {
        return Err(acacia_audio_core::AudioError::InvalidParameter {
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
        resolved.time_stretch = acacia_audio_voice::voice::time_stretch::TimeStretchOptions {
            tempo: ffi.tempo,
            transpose_semitones: ffi.transpose_semitones,
            quality: acacia_audio_voice::voice::time_stretch::TimeStretchQuality::try_from(
                ffi.time_stretch_quality,
            )?,
        };
        resolved.time_stretch.validate()?;
    }
    resolved.use_clip_markers = ffi.flags & PLAY_OPT_IGNORE_CLIP_MARKERS == 0;
    if ffi.flags & PLAY_OPT_LOOP_REGION != 0 {
        if ffi.loop_start >= ffi.loop_end {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "loop region",
                reason: "must be non-empty",
            });
        }
        resolved.loop_region = Some(ffi.loop_start..ffi.loop_end);
    }
    if ffi.flags & PLAY_OPT_BUS != 0 {
        resolved.bus = acacia_audio_core::BusId(ffi.bus_id);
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
    if ffi.flags & PLAY_OPT_FADE_IN != 0 {
        resolved.fade_in = resolve_fade(ffi.fade_in_seconds, ffi.fade_in_shape)?;
    }

    if ffi.flags & PLAY_OPT_CONE != 0 {
        let cone = acacia_audio_spatial::spatial::cone::DirectionalCone {
            inner_angle: ffi.cone_inner_angle,
            outer_angle: ffi.cone_outer_angle,
            outer_gain: ffi.cone_outer_gain,
            forward: glam::Vec3::new(ffi.cone_forward_x, ffi.cone_forward_y, ffi.cone_forward_z),
        };
        cone.validate()?;
        resolved.cone = Some(cone);
    }
    if ffi.flags & PLAY_OPT_OCCLUSION != 0 {
        let occlusion = acacia_audio_spatial::spatial::occlusion::OcclusionParams {
            occlusion: ffi.occlusion,
            obstruction: ffi.obstruction,
        };
        occlusion.validate()?;
        resolved.occlusion = occlusion;
    }
    if ffi.flags & PLAY_OPT_MUSICAL_START != 0 && ffi.flags & PLAY_OPT_START_SAMPLE == 0 {
        return Err(acacia_audio_core::AudioError::InvalidParameter {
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
        let invalid = || acacia_audio_core::AudioError::InvalidParameter {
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

#[cfg(test)]
#[path = "../tests/ffi/options/mod.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "../tests/ffi/options/spatializer_tests/mod.rs"]
pub(crate) mod spatializer_tests;
