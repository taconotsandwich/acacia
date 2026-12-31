//! The checked field writes of the 2D lighting components.
//!
//! Each `check_set_*` is the one copy of the rule for its field, and its
//! `apply_set_*` writes what the check returned. The component setters and
//! builders run the pair, so the C ABI and Rust scripts, which write through
//! them, refuse the same values.

use acacia_app::SortLayer;
use acacia_core::{Color, TextureRef};
use glam::{Vec2, Vec3};

use crate::components::{AmbientLight, DirectionalLight2D, PointLight2D, ShadowCaster, SpotLight2D};
use crate::error::Light2DError;

fn check_color(color: Color) -> Result<Color, Light2DError> {
    if [color.r, color.g, color.b]
        .iter()
        .all(|channel| (0.0..=1.0).contains(channel))
    {
        Ok(color)
    } else {
        Err(Light2DError::ColorOutOfRange)
    }
}

fn check_intensity(intensity: f32) -> Result<f32, Light2DError> {
    if intensity.is_finite() && intensity >= 0.0 {
        Ok(intensity)
    } else {
        Err(Light2DError::IntensityOutOfRange)
    }
}

fn check_positive(value: f32, error: Light2DError) -> Result<f32, Light2DError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(error)
    }
}

fn check_unit_interval(value: f32, error: Light2DError) -> Result<f32, Light2DError> {
    if (0.0..=1.0).contains(&value) {
        Ok(value)
    } else {
        Err(error)
    }
}

fn check_spot_angle(angle: f32) -> Result<f32, Light2DError> {
    if (0.0..=std::f32::consts::PI).contains(&angle) {
        Ok(angle)
    } else {
        Err(Light2DError::SpotAngleOutOfRange)
    }
}

pub(crate) fn normalize_sort_layers(mut layers: Vec<SortLayer>) -> Vec<SortLayer> {
    layers.sort_unstable_by_key(|layer| layer.index());
    layers.dedup();
    layers
}

/// Pack a list of sort layers into a 256-bit mask (`[0; 8]` for empty).
pub fn sort_layers_to_bitset(layers: &[SortLayer]) -> [u32; 8] {
    let mut bits = [0u32; 8];
    for layer in layers {
        let index = usize::from(layer.index());
        bits[index >> 5] |= 1u32 << (index & 31);
    }
    bits
}

/// Unpack a 256-bit mask into sorted ascending [`SortLayer`] values (`[0; 8]`
/// becomes an empty list).
pub fn bitset_to_sort_layers(bits: [u32; 8]) -> Vec<SortLayer> {
    let mut layers = Vec::new();
    for (word_index, mut word) in bits.into_iter().enumerate() {
        let base = (word_index as u8) << 5;
        while word != 0 {
            let bit = word.trailing_zeros() as u8;
            layers.push(SortLayer::new(base + bit));
            word &= word - 1;
        }
    }
    layers
}

pub fn check_set_point_light_2d_color(_current: &PointLight2D, color: Color) -> Result<Color, Light2DError> {
    check_color(color)
}

pub fn apply_set_point_light_2d_color(target: &mut PointLight2D, color: Color) {
    target.color = Vec3::new(color.r, color.g, color.b);
}

pub fn check_set_point_light_2d_intensity(_current: &PointLight2D, intensity: f32) -> Result<f32, Light2DError> {
    check_intensity(intensity)
}

pub fn apply_set_point_light_2d_intensity(target: &mut PointLight2D, intensity: f32) {
    target.intensity = intensity;
}

pub fn check_set_point_light_2d_radius(_current: &PointLight2D, radius: f32) -> Result<f32, Light2DError> {
    check_positive(radius, Light2DError::RadiusOutOfRange)
}

pub fn apply_set_point_light_2d_radius(target: &mut PointLight2D, radius: f32) {
    target.radius = radius;
}

pub fn check_set_point_light_2d_falloff(_current: &PointLight2D, falloff: f32) -> Result<f32, Light2DError> {
    check_positive(falloff, Light2DError::FalloffOutOfRange)
}

pub fn apply_set_point_light_2d_falloff(target: &mut PointLight2D, falloff: f32) {
    target.falloff = falloff;
}

pub fn check_set_point_light_2d_falloff_bands(_current: &PointLight2D, falloff_bands: u32) -> u32 {
    falloff_bands
}

pub fn apply_set_point_light_2d_falloff_bands(target: &mut PointLight2D, falloff_bands: u32) {
    target.falloff_bands = falloff_bands;
}

pub fn check_set_point_light_2d_dither(_current: &PointLight2D, dither: f32) -> Result<f32, Light2DError> {
    check_unit_interval(dither, Light2DError::DitherOutOfRange)
}

pub fn apply_set_point_light_2d_dither(target: &mut PointLight2D, dither: f32) {
    target.dither = dither;
}

pub fn check_set_point_light_2d_casts_shadows(_current: &PointLight2D, casts_shadows: bool) -> bool {
    casts_shadows
}

pub fn apply_set_point_light_2d_casts_shadows(target: &mut PointLight2D, casts_shadows: bool) {
    target.casts_shadows = casts_shadows;
}

pub fn check_set_point_light_2d_shadow_strength(
    _current: &PointLight2D,
    shadow_strength: f32,
) -> Result<f32, Light2DError> {
    check_unit_interval(shadow_strength, Light2DError::ShadowStrengthOutOfRange)
}

pub fn apply_set_point_light_2d_shadow_strength(target: &mut PointLight2D, shadow_strength: f32) {
    target.shadow_strength = shadow_strength;
}

pub fn check_set_point_light_2d_shadow_softness(
    _current: &PointLight2D,
    shadow_softness: f32,
) -> Result<f32, Light2DError> {
    check_unit_interval(shadow_softness, Light2DError::ShadowSoftnessOutOfRange)
}

pub fn apply_set_point_light_2d_shadow_softness(target: &mut PointLight2D, shadow_softness: f32) {
    target.shadow_softness = shadow_softness;
}

pub fn check_set_point_light_2d_target_sort_layers(_current: &PointLight2D, layers: Vec<SortLayer>) -> Vec<SortLayer> {
    normalize_sort_layers(layers)
}

pub fn apply_set_point_light_2d_target_sort_layers(target: &mut PointLight2D, layers: Vec<SortLayer>) {
    target.target_sort_layers = layers;
}

/// Every texture reference is a cookie the light takes, the nil one for none,
/// so the write has no check.
pub fn apply_set_point_light_2d_cookie(target: &mut PointLight2D, cookie: TextureRef) {
    target.cookie = cookie;
}

pub fn check_set_spot_light_2d_color(_current: &SpotLight2D, color: Color) -> Result<Color, Light2DError> {
    check_color(color)
}

pub fn apply_set_spot_light_2d_color(target: &mut SpotLight2D, color: Color) {
    target.color = Vec3::new(color.r, color.g, color.b);
}

pub fn check_set_spot_light_2d_intensity(_current: &SpotLight2D, intensity: f32) -> Result<f32, Light2DError> {
    check_intensity(intensity)
}

pub fn apply_set_spot_light_2d_intensity(target: &mut SpotLight2D, intensity: f32) {
    target.intensity = intensity;
}

pub fn check_set_spot_light_2d_radius(_current: &SpotLight2D, radius: f32) -> Result<f32, Light2DError> {
    check_positive(radius, Light2DError::RadiusOutOfRange)
}

pub fn apply_set_spot_light_2d_radius(target: &mut SpotLight2D, radius: f32) {
    target.radius = radius;
}

pub fn check_set_spot_light_2d_falloff(_current: &SpotLight2D, falloff: f32) -> Result<f32, Light2DError> {
    check_positive(falloff, Light2DError::FalloffOutOfRange)
}

pub fn apply_set_spot_light_2d_falloff(target: &mut SpotLight2D, falloff: f32) {
    target.falloff = falloff;
}

pub fn check_set_spot_light_2d_inner_angle(current: &SpotLight2D, inner_angle: f32) -> Result<f32, Light2DError> {
    let inner_angle = check_spot_angle(inner_angle)?;
    if inner_angle > current.outer_angle {
        return Err(Light2DError::InnerAngleExceedsOuter);
    }
    Ok(inner_angle)
}

pub fn apply_set_spot_light_2d_inner_angle(target: &mut SpotLight2D, inner_angle: f32) {
    target.inner_angle = inner_angle;
}

pub fn check_set_spot_light_2d_outer_angle(current: &SpotLight2D, outer_angle: f32) -> Result<f32, Light2DError> {
    let outer_angle = check_spot_angle(outer_angle)?;
    if current.inner_angle > outer_angle {
        return Err(Light2DError::InnerAngleExceedsOuter);
    }
    Ok(outer_angle)
}

pub fn apply_set_spot_light_2d_outer_angle(target: &mut SpotLight2D, outer_angle: f32) {
    target.outer_angle = outer_angle;
}

pub fn check_set_spot_light_2d_falloff_bands(_current: &SpotLight2D, falloff_bands: u32) -> u32 {
    falloff_bands
}

pub fn apply_set_spot_light_2d_falloff_bands(target: &mut SpotLight2D, falloff_bands: u32) {
    target.falloff_bands = falloff_bands;
}

pub fn check_set_spot_light_2d_dither(_current: &SpotLight2D, dither: f32) -> Result<f32, Light2DError> {
    check_unit_interval(dither, Light2DError::DitherOutOfRange)
}

pub fn apply_set_spot_light_2d_dither(target: &mut SpotLight2D, dither: f32) {
    target.dither = dither;
}

pub fn check_set_spot_light_2d_casts_shadows(_current: &SpotLight2D, casts_shadows: bool) -> bool {
    casts_shadows
}

pub fn apply_set_spot_light_2d_casts_shadows(target: &mut SpotLight2D, casts_shadows: bool) {
    target.casts_shadows = casts_shadows;
}

pub fn check_set_spot_light_2d_shadow_strength(
    _current: &SpotLight2D,
    shadow_strength: f32,
) -> Result<f32, Light2DError> {
    check_unit_interval(shadow_strength, Light2DError::ShadowStrengthOutOfRange)
}

pub fn apply_set_spot_light_2d_shadow_strength(target: &mut SpotLight2D, shadow_strength: f32) {
    target.shadow_strength = shadow_strength;
}

pub fn check_set_spot_light_2d_shadow_softness(
    _current: &SpotLight2D,
    shadow_softness: f32,
) -> Result<f32, Light2DError> {
    check_unit_interval(shadow_softness, Light2DError::ShadowSoftnessOutOfRange)
}

pub fn apply_set_spot_light_2d_shadow_softness(target: &mut SpotLight2D, shadow_softness: f32) {
    target.shadow_softness = shadow_softness;
}

pub fn check_set_spot_light_2d_target_sort_layers(_current: &SpotLight2D, layers: Vec<SortLayer>) -> Vec<SortLayer> {
    normalize_sort_layers(layers)
}

pub fn apply_set_spot_light_2d_target_sort_layers(target: &mut SpotLight2D, layers: Vec<SortLayer>) {
    target.target_sort_layers = layers;
}

/// Every texture reference is a cookie the light takes, the nil one for none,
/// so the write has no check.
pub fn apply_set_spot_light_2d_cookie(target: &mut SpotLight2D, cookie: TextureRef) {
    target.cookie = cookie;
}

pub fn check_set_directional_light_2d_color(
    _current: &DirectionalLight2D,
    color: Color,
) -> Result<Color, Light2DError> {
    check_color(color)
}

pub fn apply_set_directional_light_2d_color(target: &mut DirectionalLight2D, color: Color) {
    target.color = Vec3::new(color.r, color.g, color.b);
}

pub fn check_set_directional_light_2d_intensity(
    _current: &DirectionalLight2D,
    intensity: f32,
) -> Result<f32, Light2DError> {
    check_intensity(intensity)
}

pub fn apply_set_directional_light_2d_intensity(target: &mut DirectionalLight2D, intensity: f32) {
    target.intensity = intensity;
}

/// Refuses a direction whose squared length is zero or not finite, since the
/// renderer normalizes it.
pub fn check_set_directional_light_2d_direction(
    _current: &DirectionalLight2D,
    direction: Vec2,
) -> Result<Vec2, Light2DError> {
    let length_squared = direction.length_squared();
    if length_squared.is_finite() && length_squared > 0.0 {
        Ok(direction)
    } else {
        Err(Light2DError::DirectionOutOfRange)
    }
}

pub fn apply_set_directional_light_2d_direction(target: &mut DirectionalLight2D, direction: Vec2) {
    target.direction = direction;
}

pub fn check_set_directional_light_2d_target_sort_layers(
    _current: &DirectionalLight2D,
    layers: Vec<SortLayer>,
) -> Vec<SortLayer> {
    normalize_sort_layers(layers)
}

pub fn apply_set_directional_light_2d_target_sort_layers(target: &mut DirectionalLight2D, layers: Vec<SortLayer>) {
    target.target_sort_layers = layers;
}

pub fn check_set_ambient_light_color(_current: &AmbientLight, color: Color) -> Result<Color, Light2DError> {
    check_color(color)
}

pub fn apply_set_ambient_light_color(target: &mut AmbientLight, color: Color) {
    target.color = Vec3::new(color.r, color.g, color.b);
}

pub fn check_set_ambient_light_intensity(_current: &AmbientLight, intensity: f32) -> Result<f32, Light2DError> {
    check_intensity(intensity)
}

pub fn apply_set_ambient_light_intensity(target: &mut AmbientLight, intensity: f32) {
    target.intensity = intensity;
}

pub fn check_set_ambient_light_target_sort_layers(_current: &AmbientLight, layers: Vec<SortLayer>) -> Vec<SortLayer> {
    normalize_sort_layers(layers)
}

pub fn apply_set_ambient_light_target_sort_layers(target: &mut AmbientLight, layers: Vec<SortLayer>) {
    target.target_sort_layers = layers;
}

/// Refuses a shadow caster polygon containing any non-finite point.
pub fn check_set_shadow_caster_shape(_current: &ShadowCaster, shape: Vec<Vec2>) -> Result<Vec<Vec2>, Light2DError> {
    if shape.iter().all(|point| point.is_finite()) {
        Ok(shape)
    } else {
        Err(Light2DError::ShapeOutOfRange)
    }
}

/// Apply a replacement polygon shape to a [`ShadowCaster`].
pub fn apply_set_shadow_caster_shape(caster: &mut ShadowCaster, shape: Vec<Vec2>) {
    caster.shape = shape;
}

#[cfg(test)]
#[path = "tests/engine.rs"]
mod tests;
