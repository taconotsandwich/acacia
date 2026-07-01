use acacia_audio::{AttenuationModel, AudioSourceSettings, BusId};

const PLAY_OPT_BUS: u32 = 1 << 0;
const PLAY_OPT_VOLUME: u32 = 1 << 1;
const PLAY_OPT_PITCH: u32 = 1 << 2;
const PLAY_OPT_PAN: u32 = 1 << 3;
const PLAY_OPT_START_TIME: u32 = 1 << 4;
const PLAY_OPT_LOOP: u32 = 1 << 5;
const PLAY_OPT_PRIORITY: u32 = 1 << 6;
const PLAY_OPT_FADE_IN: u32 = 1 << 7;
const PLAY_OPT_ATTENUATION: u32 = 1 << 8;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FfiAudioPlayOptions {
    pub flags: u32,
    pub bus_id: u32,
    pub volume: f32,
    pub pitch: f32,
    pub pan: f32,
    pub start_time: f32,
    pub loop_enabled: u8,
    pub priority: u8,
    pub attenuation_mode: u8,
    pub fade_in_seconds: f32,
    pub attenuation_min_distance: f32,
    pub attenuation_max_distance: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct ResolvedAudioPlayOptions {
    pub(super) bus: BusId,
    pub(super) volume: f32,
    pub(super) pitch: f32,
    pub(super) pan: f32,
    pub(super) looping: bool,
    pub(super) priority: u8,
    pub(super) start_seconds: f32,
    pub(super) fade_in_seconds: f32,
    pub(super) attenuation: Option<ResolvedAttenuation>,
}

#[derive(Clone, Debug)]
pub(super) struct ResolvedAttenuation {
    pub(super) min_distance: f32,
    pub(super) max_distance: f32,
    pub(super) model: AttenuationModel,
}

impl Default for ResolvedAudioPlayOptions {
    fn default() -> Self {
        Self {
            bus: BusId(0),
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: false,
            priority: 128,
            start_seconds: 0.0,
            fade_in_seconds: 0.0,
            attenuation: None,
        }
    }
}

pub(crate) unsafe fn resolve_play_options(
    options: *const FfiAudioPlayOptions,
    defaults: Option<&AudioSourceSettings>,
    force_spatial: bool,
) -> ResolvedAudioPlayOptions {
    let mut resolved = ResolvedAudioPlayOptions::default();
    if let Some(defaults) = defaults {
        resolved.bus = defaults.bus;
        resolved.volume = defaults.volume;
        resolved.pitch = defaults.pitch;
        resolved.pan = defaults.pan;
        resolved.looping = defaults.loop_enabled;
        resolved.attenuation = Some(ResolvedAttenuation {
            min_distance: defaults.min_distance,
            max_distance: defaults.max_distance,
            model: defaults.attenuation_model.clone(),
        });
    } else if force_spatial {
        resolved.attenuation = Some(ResolvedAttenuation {
            min_distance: 1.0,
            max_distance: 100.0,
            model: AttenuationModel::InverseSquared,
        });
    }

    if options.is_null() {
        return resolved;
    }

    let ffi = *options;
    if ffi.flags & PLAY_OPT_BUS != 0 {
        resolved.bus = BusId(ffi.bus_id);
    }
    if ffi.flags & PLAY_OPT_VOLUME != 0 {
        resolved.volume = ffi.volume;
    }
    if ffi.flags & PLAY_OPT_PITCH != 0 {
        resolved.pitch = ffi.pitch;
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
        resolved.attenuation = Some(ResolvedAttenuation {
            min_distance,
            max_distance,
            model: attenuation_model_from_u8(ffi.attenuation_mode),
        });
    }
    if ffi.flags & PLAY_OPT_FADE_IN != 0 {
        resolved.fade_in_seconds = if ffi.fade_in_seconds.is_finite() && ffi.fade_in_seconds > 0.0 {
            ffi.fade_in_seconds
        } else {
            0.0
        };
    }

    resolved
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
