use crate::{Attenuation, AttenuationModel, AudioSourceSettings, Fade, PlayOptions};

const PLAY_OPT_BUS: u32 = 1 << 0;
const PLAY_OPT_VOLUME: u32 = 1 << 1;
const PLAY_OPT_PITCH: u32 = 1 << 2;
const PLAY_OPT_PAN: u32 = 1 << 3;
const PLAY_OPT_START_TIME: u32 = 1 << 4;
const PLAY_OPT_LOOP: u32 = 1 << 5;
const PLAY_OPT_PRIORITY: u32 = 1 << 6;
const PLAY_OPT_FADE_IN: u32 = 1 << 7;
const PLAY_OPT_ATTENUATION: u32 = 1 << 8;
const PLAY_OPT_CONE: u32 = 1 << 9;
const PLAY_OPT_OCCLUSION: u32 = 1 << 10;
const PLAY_OPT_START_SAMPLE: u32 = 1 << 11;
const PLAY_OPT_SPATIALIZER: u32 = 1 << 12;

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
    pub spatializer_name: *const u8,
    pub spatializer_length: u32,
}

pub(crate) unsafe fn resolve_play_options(
    options: *const FfiAudioPlayOptions,
    defaults: Option<&AudioSourceSettings>,
    force_spatial: bool,
) -> Result<PlayOptions, crate::AudioError> {
    let mut resolved = PlayOptions::default();
    if let Some(defaults) = defaults {
        resolved.bus = defaults.bus;
        resolved.volume = defaults.volume;
        resolved.pitch = defaults.pitch;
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

    if options.is_null() {
        return Ok(resolved);
    }

    let ffi = *options;
    if ffi.flags & PLAY_OPT_BUS != 0 {
        resolved.bus = crate::BusId(ffi.bus_id);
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
    if ffi.flags & PLAY_OPT_START_SAMPLE != 0 {
        resolved.start_at = Some(ffi.start_sample);
    }
    if ffi.flags & PLAY_OPT_SPATIALIZER != 0 {
        let invalid = || crate::AudioError::InvalidParameter {
            name: "spatializer",
            reason: "must be a non-empty UTF-8 name of at most 256 bytes",
        };
        if ffi.spatializer_name.is_null() || !(1..=256).contains(&ffi.spatializer_length) {
            return Err(invalid());
        }
        let bytes =
            std::slice::from_raw_parts(ffi.spatializer_name, ffi.spatializer_length as usize);
        let name = std::str::from_utf8(bytes).map_err(|_| invalid())?;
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
            })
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
mod tests {
    use super::*;

    #[test]
    fn authored_fade_shape_crosses_play_options_and_invalid_values_fail() {
        let mut options = FfiAudioPlayOptions {
            flags: PLAY_OPT_FADE_IN,
            fade_in_shape: 3,
            fade_in_seconds: 0.25,
            ..Default::default()
        };
        assert_eq!(
            unsafe { resolve_play_options(&options, None, false) }
                .unwrap()
                .fade_in,
            Fade::s_curve(0.25)
        );
        options.fade_in_shape = 255;
        assert!(unsafe { resolve_play_options(&options, None, false) }.is_err());
        options.fade_in_shape = 0;
        options.fade_in_seconds = f32::NAN;
        assert!(unsafe { resolve_play_options(&options, None, false) }.is_err());
    }
}

#[cfg(test)]
mod spatializer_tests {
    use super::*;

    #[test]
    fn spatializer_name_is_copied_before_the_callers_buffer_expires() {
        let mut bytes = b"user-renderer".to_vec();
        let mut ffi = FfiAudioPlayOptions {
            flags: PLAY_OPT_SPATIALIZER,
            spatializer_name: bytes.as_ptr(),
            spatializer_length: bytes.len() as u32,
            ..Default::default()
        };
        let options = unsafe { resolve_play_options(&ffi, None, false) }.unwrap();
        bytes.fill(0xff);
        assert_eq!(options.spatializer.as_deref(), Some("user-renderer"));
        assert!(unsafe { resolve_play_options(&ffi, None, false) }.is_err());
        ffi.spatializer_length = 257;
        assert!(unsafe { resolve_play_options(&ffi, None, false) }.is_err());
        ffi.spatializer_length = 4;
        ffi.spatializer_name = std::ptr::null();
        assert!(unsafe { resolve_play_options(&ffi, None, false) }.is_err());
    }
}
