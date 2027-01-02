//! What the other audio crates need of the spatial script types. Games cannot
//! name this module.

use std::f32::consts::TAU;

use crate::spatial::attenuation::AudioAttenuationMode;
use crate::spatial::cone::AudioCone;
use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
use acacia_binary::Value;
use acacia_core::engine::{ToGlam, ToScript};
use glam::Vec3;

use crate::AudioAmbisonicOptions;
use crate::schema::{AudioReflectSettings, AudioSurfaceMaterial, AudioSurfaceMaterialDefinition};

/// A project has one set of reflection settings, in this document.
pub const REFLECT_SETTINGS_PATH: &str = "assets/audio/reflections.acaciadata";

/// Decode the binary value form and validate it.
pub fn reflect_settings_from_value(value: Value) -> Result<AudioReflectSettings, AudioError> {
    let settings: AudioReflectSettings =
        acacia_binary::from_value(value).map_err(|error| acacia_audio_core::validation::invalid(error.to_string()))?;
    settings.validate()?;
    Ok(settings)
}

pub fn surface_material_definition(material: &AudioSurfaceMaterial) -> &AudioSurfaceMaterialDefinition {
    &material.definition
}

/// The same options with a unit rotation, or the reason the rotation has none.
pub fn normalized_ambisonic_options(options: AudioAmbisonicOptions) -> Result<AudioAmbisonicOptions, AudioError> {
    Ok(AudioAmbisonicOptions {
        rotation: acacia_audio_core::channels::ambisonics::normalize_rotation(options.rotation.to_glam())?.to_script(),
        ..options
    })
}

/// Evaluate attenuation at a given distance.
/// Returns a gain value in [0.0, 1.0].
pub fn attenuation_gain(model: &AudioAttenuationMode, distance: f32, min_distance: f32, max_distance: f32) -> f32 {
    let distance = distance.clamp(min_distance, max_distance);
    let range = max_distance - min_distance;
    if range <= 0.0 {
        return 1.0;
    }

    match model {
        AudioAttenuationMode::Linear => 1.0 - (distance - min_distance) / range,
        AudioAttenuationMode::Inverse => min_distance / distance,
        AudioAttenuationMode::InverseSquared => {
            let ratio = min_distance / distance;
            ratio * ratio
        }
        AudioAttenuationMode::Logarithmic => {
            let ln_ratio = (max_distance / min_distance).ln();
            if ln_ratio <= 0.0 {
                return 1.0;
            }
            (1.0 - (distance / min_distance).ln() / ln_ratio).clamp(0.0, 1.0)
        }
        AudioAttenuationMode::Custom { curve } => {
            if curve.is_empty() {
                1.0
            } else {
                acacia_curve::sample_linear_pairs(curve, distance)
            }
        }
    }
}

pub fn cone_gain(cone: AudioCone, toward_listener: Vec3) -> f32 {
    let forward = cone.forward.to_glam().normalize_or_zero();
    let direction = toward_listener.normalize_or_zero();
    if !forward.is_finite() || !direction.is_finite() || forward == Vec3::ZERO || direction == Vec3::ZERO {
        return 1.0;
    }
    let inner = crate::spatial::cone::finite(cone.inner_angle, TAU).clamp(0.0, TAU) * 0.5;
    let outer = crate::spatial::cone::finite(cone.outer_angle, TAU).clamp(inner * 2.0, TAU) * 0.5;
    let outer_gain = crate::spatial::cone::finite(cone.outer_gain, 1.0).clamp(0.0, 1.0);
    let angle = forward.dot(direction).clamp(-1.0, 1.0).acos();
    if angle <= inner {
        1.0
    } else if angle >= outer {
        outer_gain
    } else {
        1.0 + (outer_gain - 1.0) * (angle - inner) / (outer - inner)
    }
}
