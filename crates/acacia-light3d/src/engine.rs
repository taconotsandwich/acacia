//! Engine-facing validation, decode, capture, and write helpers for 3D
//! lighting components and baked lighting assets.

use acacia_binary::BinaryError;
use acacia_core::Entity;
use acacia_ecs::World;
use glam::Vec3;

use crate::area::{DiscLight, RectLight};
use crate::bake_profile::LightingBakeProfile;
use crate::components::{DirectionalLight3D, PointLight3D, SpotLight};
use crate::lightmap_data::LightmapData;
use crate::probe_volume::ProbeVolume;
use crate::probe_volume_data::{ProbeVolumeData, ProbeVolumeSample};
use crate::reflection::ReflectionProbe;
use crate::reflection_data::ReflectionProbeData;
use crate::shadow::{ShadowFilter, ShadowQuality};
use crate::shadows::{Shadows, ShadowsError};

/// The `type` an `.acaciadata` file names to hold a [`LightingBakeProfile`].
pub const LIGHTING_BAKE_PROFILE_DATA_TYPE: &str = LightingBakeProfile::DATA_TYPE;

/// Whether a [`LightingBakeProfile`] traces at least one path per probe and
/// has valid lightmap dimensions.
pub fn lighting_bake_profile_is_valid(profile: &LightingBakeProfile) -> bool {
    profile.is_valid()
}

/// Pack L1 lightmap texels from per-texel [`ProbeVolumeSample`]s.
pub fn lightmap_data_from_samples(size: [u32; 2], samples: &[ProbeVolumeSample]) -> Result<LightmapData, &'static str> {
    LightmapData::from_samples(size, samples)
}

/// Unpack a single [`ProbeVolumeSample`] from a [`LightmapData`].
pub fn lightmap_data_sample(data: &LightmapData, index: usize) -> Option<ProbeVolumeSample> {
    data.sample(index)
}

/// Decode a binary [`LightmapData`] payload.
pub fn lightmap_data_decode(bytes: &[u8]) -> Result<LightmapData, BinaryError> {
    LightmapData::decode(bytes)
}

/// Whether a [`ProbeVolume`] has finite positive size/spacing and finite
/// non-negative blend distance.
pub fn probe_volume_is_valid(volume: &ProbeVolume) -> bool {
    volume.is_valid()
}

/// Local-space positions of every probe in a [`ProbeVolume`], x fastest.
pub fn probe_volume_positions(volume: &ProbeVolume) -> Vec<Vec3> {
    volume.probe_positions()
}

/// Pack L1 probe samples into a [`ProbeVolumeData`].
pub fn probe_volume_data_from_samples(
    counts: [u32; 3],
    samples: &[ProbeVolumeSample],
) -> Result<ProbeVolumeData, &'static str> {
    ProbeVolumeData::from_samples(counts, samples)
}

/// Total number of probes stored in `data`.
pub fn probe_volume_data_probe_count(data: &ProbeVolumeData) -> usize {
    data.probe_count()
}

/// Unpack a single probe sample from `data`.
pub fn probe_volume_data_sample(data: &ProbeVolumeData, index: usize) -> Option<ProbeVolumeSample> {
    data.sample(index)
}

/// Decode a binary [`ProbeVolumeData`] payload.
pub fn probe_volume_data_decode(bytes: &[u8]) -> Result<ProbeVolumeData, BinaryError> {
    ProbeVolumeData::decode(bytes)
}

/// Decode a binary [`ReflectionProbeData`] payload.
pub fn reflection_probe_data_decode(bytes: &[u8]) -> Result<ReflectionProbeData, BinaryError> {
    ReflectionProbeData::decode(bytes)
}

/// Request a complete realtime capture for `entity`, coalescing repeated
/// requests.
pub fn request_reflection_probe_capture(world: &mut World, entity: Entity) -> bool {
    ReflectionProbe::request_capture(world, entity)
}

/// Validation failure for a 3D light, reflection probe, or probe volume write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Light3DWriteError {
    #[error("{0} must be finite and in 0..=1")]
    ColorChannelOutOfRange(&'static str),
    #[error("{0} must be finite and non-negative")]
    NegativeOrNonFinite(&'static str),
    #[error("{0} must be finite and positive")]
    NonPositiveOrNonFinite(&'static str),
    #[error("light shadow flags must be 0 or 1")]
    InvalidShadowFlags,
    #[error("light shadow resolution must be greater than zero")]
    ZeroShadowResolution,
    #[error("invalid atmosphere light role")]
    InvalidAtmosphereLight,
    #[error("light angular diameter must not exceed 180 degrees")]
    AngularDiameterTooLarge,
    #[error("{0} must be finite and between 0 and PI radians")]
    SpotAngleOutOfRange(&'static str),
    #[error("spot light inner angle must not exceed outer angle")]
    InnerAngleExceedsOuter,
    #[error("invalid reflection probe mode, influence or dimensions")]
    InvalidReflectionProbe,
    #[error("invalid probe volume mode, size, spacing or blend distance")]
    InvalidProbeVolume,
}

fn check_unit(value: f32, field: &'static str) -> Result<f32, Light3DWriteError> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(Light3DWriteError::ColorChannelOutOfRange(field));
    }
    Ok(value)
}

fn check_color(color: Vec3) -> Result<Vec3, Light3DWriteError> {
    check_unit(color.x, "light color red")?;
    check_unit(color.y, "light color green")?;
    check_unit(color.z, "light color blue")?;
    Ok(color)
}

fn check_non_negative(value: f32, field: &'static str) -> Result<f32, Light3DWriteError> {
    if !value.is_finite() || value < 0.0 {
        return Err(Light3DWriteError::NegativeOrNonFinite(field));
    }
    Ok(value)
}

fn check_positive(value: f32, field: &'static str) -> Result<f32, Light3DWriteError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(Light3DWriteError::NonPositiveOrNonFinite(field));
    }
    Ok(value)
}

fn check_spot_angle(value: f32, name: &'static str) -> Result<f32, Light3DWriteError> {
    if !value.is_finite() || !(0.0..=std::f32::consts::PI).contains(&value) {
        return Err(Light3DWriteError::SpotAngleOutOfRange(name));
    }
    Ok(value)
}

fn check_shadow_resolution(shadow_resolution: u32) -> Result<u32, Light3DWriteError> {
    if shadow_resolution == 0 {
        return Err(Light3DWriteError::ZeroShadowResolution);
    }
    Ok(shadow_resolution)
}

/// Check a replacement [`DirectionalLight3D`] for an existing component.
pub fn check_replace_directional_light_3d(
    _current: &DirectionalLight3D,
    next: DirectionalLight3D,
) -> Result<DirectionalLight3D, Light3DWriteError> {
    check_color(next.color)?;
    check_non_negative(next.intensity, "light intensity")?;
    check_shadow_resolution(next.shadow_resolution)?;
    if check_non_negative(next.angular_diameter, "light angular diameter")? > 180.0 {
        return Err(Light3DWriteError::AngularDiameterTooLarge);
    }
    Ok(next)
}

/// Replace `target` with a validated [`DirectionalLight3D`].
pub fn apply_replace_directional_light_3d(target: &mut DirectionalLight3D, validated: DirectionalLight3D) {
    *target = validated;
}

/// Check a replacement [`PointLight3D`] for an existing component.
pub fn check_replace_point_light_3d(
    _current: &PointLight3D,
    next: PointLight3D,
) -> Result<PointLight3D, Light3DWriteError> {
    check_color(next.color)?;
    check_non_negative(next.intensity, "light intensity")?;
    check_shadow_resolution(next.shadow_resolution)?;
    check_non_negative(next.source_radius, "light source radius")?;
    check_positive(next.range, "light range")?;
    Ok(next)
}

/// Replace `target` with a validated [`PointLight3D`].
pub fn apply_replace_point_light_3d(target: &mut PointLight3D, validated: PointLight3D) {
    *target = validated;
}

/// Check a replacement [`SpotLight`] for an existing component.
pub fn check_replace_spot_light(_current: &SpotLight, next: SpotLight) -> Result<SpotLight, Light3DWriteError> {
    check_color(next.color)?;
    check_non_negative(next.intensity, "light intensity")?;
    check_shadow_resolution(next.shadow_resolution)?;
    check_non_negative(next.source_radius, "light source radius")?;
    check_positive(next.range, "light range")?;
    let inner_angle = check_spot_angle(next.inner_angle, "spot light inner angle")?;
    let outer_angle = check_spot_angle(next.outer_angle, "spot light outer angle")?;
    if inner_angle > outer_angle {
        return Err(Light3DWriteError::InnerAngleExceedsOuter);
    }
    Ok(next)
}

/// Replace `target` with a validated [`SpotLight`].
pub fn apply_replace_spot_light(target: &mut SpotLight, validated: SpotLight) {
    *target = validated;
}

/// Check a replacement [`RectLight`] for an existing component.
pub fn check_replace_rect_light(_current: &RectLight, next: RectLight) -> Result<RectLight, Light3DWriteError> {
    check_color(next.color)?;
    check_non_negative(next.intensity, "light intensity")?;
    check_shadow_resolution(next.shadow_resolution)?;
    check_positive(next.size.x, "rect light width")?;
    check_positive(next.size.y, "rect light height")?;
    Ok(next)
}

/// Replace `target` with a validated [`RectLight`].
pub fn apply_replace_rect_light(target: &mut RectLight, validated: RectLight) {
    *target = validated;
}

/// Check a replacement [`DiscLight`] for an existing component.
pub fn check_replace_disc_light(_current: &DiscLight, next: DiscLight) -> Result<DiscLight, Light3DWriteError> {
    check_color(next.color)?;
    check_non_negative(next.intensity, "light intensity")?;
    check_shadow_resolution(next.shadow_resolution)?;
    check_positive(next.radius, "disc light radius")?;
    Ok(next)
}

/// Replace `target` with a validated [`DiscLight`].
pub fn apply_replace_disc_light(target: &mut DiscLight, validated: DiscLight) {
    *target = validated;
}

/// Check a replacement [`ReflectionProbe`] for an existing component.
pub fn check_replace_reflection_probe(
    _current: &ReflectionProbe,
    next: ReflectionProbe,
) -> Result<ReflectionProbe, Light3DWriteError> {
    if !next.center.is_finite()
        || !next.size.is_finite()
        || next.size.min_element() <= 0.0
        || !next.radius.is_finite()
        || next.radius <= 0.0
        || !next.blend_distance.is_finite()
        || next.blend_distance < 0.0
    {
        return Err(Light3DWriteError::InvalidReflectionProbe);
    }
    Ok(next)
}

/// Replace `target` with a validated [`ReflectionProbe`].
pub fn apply_replace_reflection_probe(target: &mut ReflectionProbe, validated: ReflectionProbe) {
    *target = validated;
}

/// Check a replacement [`ProbeVolume`] for an existing component.
pub fn check_replace_probe_volume(_current: &ProbeVolume, next: ProbeVolume) -> Result<ProbeVolume, Light3DWriteError> {
    if !next.is_valid() {
        return Err(Light3DWriteError::InvalidProbeVolume);
    }
    Ok(next)
}

/// Replace `target` with a validated [`ProbeVolume`].
pub fn apply_replace_probe_volume(target: &mut ProbeVolume, validated: ProbeVolume) {
    *target = validated;
}

/// The atlas size [`Shadows::set_atlas_size`] sets for `atlas_size`.
pub fn check_set_shadows_atlas_size(_current: &Shadows, atlas_size: Option<u32>) -> Result<Option<u32>, ShadowsError> {
    crate::shadows::check_atlas_size(atlas_size)
}

/// The cascade count [`Shadows::set_cascade_count`] sets for `cascade_count`.
pub fn check_set_shadows_cascade_count(
    _current: &Shadows,
    cascade_count: Option<u32>,
) -> Result<Option<u32>, ShadowsError> {
    crate::shadows::check_cascade_count(cascade_count)
}

pub fn apply_set_shadows_quality(target: &mut Shadows, quality: Option<ShadowQuality>) {
    crate::shadows::set_quality(target, quality);
}

pub fn apply_set_shadows_atlas_size(target: &mut Shadows, atlas_size: Option<u32>) {
    crate::shadows::set_atlas_size(target, atlas_size);
}

pub fn apply_set_shadows_cascade_count(target: &mut Shadows, cascade_count: Option<u32>) {
    crate::shadows::set_cascade_count(target, cascade_count);
}

pub fn apply_set_shadows_filter(target: &mut Shadows, filter: Option<ShadowFilter>) {
    crate::shadows::set_filter(target, filter);
}

#[cfg(test)]
#[path = "tests/engine.rs"]
mod tests;
