//! Engine-facing decode, capture and write helpers for the 3D lighting
//! components and baked lighting assets.
//!
//! Each `check_set_*` is the one copy of the rule for its field, and its
//! `apply_set_*` writes what the check returned. The component setters and
//! builders run the pair, so the C ABI, the editor and Rust scripts, which all
//! write through them, refuse the same values.

use acacia_binary::BinaryError;
use acacia_core::{Color, Entity};
use acacia_ecs::World;
use glam::{Vec2, Vec3};

use crate::area::{DiscLight, RectLight};
use crate::bake_profile::LightingBakeProfile;
use crate::components::{DirectionalLight3D, PointLight3D, SpotLight3D};
use crate::error::Light3DError;
use crate::lightmap_data::LightmapData;
use crate::probe_volume::{ProbeVolume, ProbeVolumeMode};
use crate::probe_volume_data::{ProbeVolumeData, ProbeVolumeSample};
use crate::reflection::{ReflectionProbe, ReflectionProbeMode, ReflectionProbeRequests};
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

/// Whether every setter of a [`ProbeVolume`] would take the value it has.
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

/// Check whether `probe` can queue a realtime capture.
pub fn check_reflection_probe_capture(probe: Option<&ReflectionProbe>) -> Result<(), Light3DError> {
    match probe {
        None => Err(Light3DError::MissingReflectionProbe),
        Some(probe) if probe.mode != ReflectionProbeMode::Realtime => Err(Light3DError::NotRealtimeProbe),
        Some(_) => Ok(()),
    }
}

/// Queue a realtime capture for `entity` in `requests`, coalescing repeated
/// requests.
pub fn enqueue_reflection_probe_capture(requests: &mut ReflectionProbeRequests, entity: Entity) {
    requests.insert(entity);
}

/// Drain all pending realtime capture requests without removing the resource.
pub fn take_reflection_probe_requests(world: &mut World) -> ReflectionProbeRequests {
    let Some(existing) = world.get_resource::<ReflectionProbeRequests>() else {
        return ReflectionProbeRequests::default();
    };
    if existing.is_empty() {
        return ReflectionProbeRequests::default();
    }
    drop(existing);
    let mut requests = world.resource_mut::<ReflectionProbeRequests>();
    requests.take()
}

/// Request a complete realtime capture for `entity`, coalescing repeated
/// requests.
pub fn request_reflection_probe_capture(world: &mut World, entity: Entity) -> bool {
    if check_reflection_probe_capture(world.get_component::<ReflectionProbe>(entity).as_deref()).is_err() {
        return false;
    }
    if world.get_resource::<ReflectionProbeRequests>().is_none() {
        world.insert_resource(ReflectionProbeRequests::default());
    }
    let already_queued = world.resource::<ReflectionProbeRequests>().contains(entity);
    if !already_queued {
        let mut requests = world.resource_mut::<ReflectionProbeRequests>();
        enqueue_reflection_probe_capture(&mut requests, entity);
    }
    true
}

fn check_color(color: Color) -> Result<Color, Light3DError> {
    if [color.r, color.g, color.b]
        .iter()
        .all(|channel| (0.0..=1.0).contains(channel))
    {
        Ok(color)
    } else {
        Err(Light3DError::ColorOutOfRange)
    }
}

fn check_non_negative(value: f32, error: Light3DError) -> Result<f32, Light3DError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(error)
    }
}

fn check_positive(value: f32, error: Light3DError) -> Result<f32, Light3DError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(error)
    }
}

fn check_spot_angle(angle: f32) -> Result<f32, Light3DError> {
    if (0.0..=std::f32::consts::PI).contains(&angle) {
        Ok(angle)
    } else {
        Err(Light3DError::SpotAngleOutOfRange)
    }
}

fn check_shadow_resolution(shadow_resolution: u32) -> Result<u32, Light3DError> {
    if shadow_resolution == 0 {
        Err(Light3DError::ShadowResolutionOutOfRange)
    } else {
        Ok(shadow_resolution)
    }
}

pub fn check_set_directional_light_3d_color(
    _current: &DirectionalLight3D,
    color: Color,
) -> Result<Color, Light3DError> {
    check_color(color)
}

pub fn apply_set_directional_light_3d_color(target: &mut DirectionalLight3D, color: Color) {
    target.color = Vec3::new(color.r, color.g, color.b);
}

pub fn check_set_directional_light_3d_intensity(
    _current: &DirectionalLight3D,
    intensity: f32,
) -> Result<f32, Light3DError> {
    check_non_negative(intensity, Light3DError::IntensityOutOfRange)
}

pub fn apply_set_directional_light_3d_intensity(target: &mut DirectionalLight3D, intensity: f32) {
    target.intensity = intensity;
}

pub fn check_set_directional_light_3d_angular_diameter(
    _current: &DirectionalLight3D,
    angular_diameter: f32,
) -> Result<f32, Light3DError> {
    if (0.0..=180.0).contains(&angular_diameter) {
        Ok(angular_diameter)
    } else {
        Err(Light3DError::AngularDiameterOutOfRange)
    }
}

pub fn apply_set_directional_light_3d_angular_diameter(target: &mut DirectionalLight3D, angular_diameter: f32) {
    target.angular_diameter = angular_diameter;
}

pub fn check_set_directional_light_3d_shadow_resolution(
    _current: &DirectionalLight3D,
    shadow_resolution: u32,
) -> Result<u32, Light3DError> {
    check_shadow_resolution(shadow_resolution)
}

pub fn apply_set_directional_light_3d_shadow_resolution(target: &mut DirectionalLight3D, shadow_resolution: u32) {
    target.shadow_resolution = shadow_resolution;
}

pub fn check_set_point_light_3d_color(_current: &PointLight3D, color: Color) -> Result<Color, Light3DError> {
    check_color(color)
}

pub fn apply_set_point_light_3d_color(target: &mut PointLight3D, color: Color) {
    target.color = Vec3::new(color.r, color.g, color.b);
}

pub fn check_set_point_light_3d_intensity(_current: &PointLight3D, intensity: f32) -> Result<f32, Light3DError> {
    check_non_negative(intensity, Light3DError::IntensityOutOfRange)
}

pub fn apply_set_point_light_3d_intensity(target: &mut PointLight3D, intensity: f32) {
    target.intensity = intensity;
}

pub fn check_set_point_light_3d_range(_current: &PointLight3D, range: f32) -> Result<f32, Light3DError> {
    check_positive(range, Light3DError::RangeOutOfRange)
}

pub fn apply_set_point_light_3d_range(target: &mut PointLight3D, range: f32) {
    target.range = range;
}

pub fn check_set_point_light_3d_source_radius(
    _current: &PointLight3D,
    source_radius: f32,
) -> Result<f32, Light3DError> {
    check_non_negative(source_radius, Light3DError::SourceRadiusOutOfRange)
}

pub fn apply_set_point_light_3d_source_radius(target: &mut PointLight3D, source_radius: f32) {
    target.source_radius = source_radius;
}

pub fn check_set_point_light_3d_shadow_resolution(
    _current: &PointLight3D,
    shadow_resolution: u32,
) -> Result<u32, Light3DError> {
    check_shadow_resolution(shadow_resolution)
}

pub fn apply_set_point_light_3d_shadow_resolution(target: &mut PointLight3D, shadow_resolution: u32) {
    target.shadow_resolution = shadow_resolution;
}

pub fn check_set_spot_light_3d_color(_current: &SpotLight3D, color: Color) -> Result<Color, Light3DError> {
    check_color(color)
}

pub fn apply_set_spot_light_3d_color(target: &mut SpotLight3D, color: Color) {
    target.color = Vec3::new(color.r, color.g, color.b);
}

pub fn check_set_spot_light_3d_intensity(_current: &SpotLight3D, intensity: f32) -> Result<f32, Light3DError> {
    check_non_negative(intensity, Light3DError::IntensityOutOfRange)
}

pub fn apply_set_spot_light_3d_intensity(target: &mut SpotLight3D, intensity: f32) {
    target.intensity = intensity;
}

pub fn check_set_spot_light_3d_range(_current: &SpotLight3D, range: f32) -> Result<f32, Light3DError> {
    check_positive(range, Light3DError::RangeOutOfRange)
}

pub fn apply_set_spot_light_3d_range(target: &mut SpotLight3D, range: f32) {
    target.range = range;
}

pub fn check_set_spot_light_3d_inner_angle(current: &SpotLight3D, inner_angle: f32) -> Result<f32, Light3DError> {
    let inner_angle = check_spot_angle(inner_angle)?;
    if inner_angle > current.outer_angle {
        return Err(Light3DError::InnerAngleExceedsOuter);
    }
    Ok(inner_angle)
}

pub fn apply_set_spot_light_3d_inner_angle(target: &mut SpotLight3D, inner_angle: f32) {
    target.inner_angle = inner_angle;
}

pub fn check_set_spot_light_3d_outer_angle(current: &SpotLight3D, outer_angle: f32) -> Result<f32, Light3DError> {
    let outer_angle = check_spot_angle(outer_angle)?;
    if current.inner_angle > outer_angle {
        return Err(Light3DError::InnerAngleExceedsOuter);
    }
    Ok(outer_angle)
}

pub fn apply_set_spot_light_3d_outer_angle(target: &mut SpotLight3D, outer_angle: f32) {
    target.outer_angle = outer_angle;
}

pub fn check_set_spot_light_3d_source_radius(_current: &SpotLight3D, source_radius: f32) -> Result<f32, Light3DError> {
    check_non_negative(source_radius, Light3DError::SourceRadiusOutOfRange)
}

pub fn apply_set_spot_light_3d_source_radius(target: &mut SpotLight3D, source_radius: f32) {
    target.source_radius = source_radius;
}

pub fn check_set_spot_light_3d_shadow_resolution(
    _current: &SpotLight3D,
    shadow_resolution: u32,
) -> Result<u32, Light3DError> {
    check_shadow_resolution(shadow_resolution)
}

pub fn apply_set_spot_light_3d_shadow_resolution(target: &mut SpotLight3D, shadow_resolution: u32) {
    target.shadow_resolution = shadow_resolution;
}

pub fn check_set_rect_light_color(_current: &RectLight, color: Color) -> Result<Color, Light3DError> {
    check_color(color)
}

pub fn apply_set_rect_light_color(target: &mut RectLight, color: Color) {
    target.color = Vec3::new(color.r, color.g, color.b);
}

pub fn check_set_rect_light_intensity(_current: &RectLight, intensity: f32) -> Result<f32, Light3DError> {
    check_non_negative(intensity, Light3DError::IntensityOutOfRange)
}

pub fn apply_set_rect_light_intensity(target: &mut RectLight, intensity: f32) {
    target.intensity = intensity;
}

pub fn check_set_rect_light_size(_current: &RectLight, size: Vec2) -> Result<Vec2, Light3DError> {
    if !size.is_finite() || size.min_element() <= 0.0 {
        return Err(Light3DError::SizeOutOfRange);
    }
    Ok(size)
}

pub fn apply_set_rect_light_size(target: &mut RectLight, size: Vec2) {
    target.size = size;
}

pub fn check_set_rect_light_shadow_resolution(
    _current: &RectLight,
    shadow_resolution: u32,
) -> Result<u32, Light3DError> {
    check_shadow_resolution(shadow_resolution)
}

pub fn apply_set_rect_light_shadow_resolution(target: &mut RectLight, shadow_resolution: u32) {
    target.shadow_resolution = shadow_resolution;
}

pub fn check_set_disc_light_color(_current: &DiscLight, color: Color) -> Result<Color, Light3DError> {
    check_color(color)
}

pub fn apply_set_disc_light_color(target: &mut DiscLight, color: Color) {
    target.color = Vec3::new(color.r, color.g, color.b);
}

pub fn check_set_disc_light_intensity(_current: &DiscLight, intensity: f32) -> Result<f32, Light3DError> {
    check_non_negative(intensity, Light3DError::IntensityOutOfRange)
}

pub fn apply_set_disc_light_intensity(target: &mut DiscLight, intensity: f32) {
    target.intensity = intensity;
}

pub fn check_set_disc_light_radius(_current: &DiscLight, radius: f32) -> Result<f32, Light3DError> {
    check_positive(radius, Light3DError::RadiusOutOfRange)
}

pub fn apply_set_disc_light_radius(target: &mut DiscLight, radius: f32) {
    target.radius = radius;
}

pub fn check_set_disc_light_shadow_resolution(
    _current: &DiscLight,
    shadow_resolution: u32,
) -> Result<u32, Light3DError> {
    check_shadow_resolution(shadow_resolution)
}

pub fn apply_set_disc_light_shadow_resolution(target: &mut DiscLight, shadow_resolution: u32) {
    target.shadow_resolution = shadow_resolution;
}

pub fn check_set_reflection_probe_center(_current: &ReflectionProbe, center: Vec3) -> Result<Vec3, Light3DError> {
    if !center.is_finite() {
        return Err(Light3DError::CenterOutOfRange);
    }
    Ok(center)
}

pub fn apply_set_reflection_probe_center(target: &mut ReflectionProbe, center: Vec3) {
    target.center = center;
}

pub fn check_set_reflection_probe_size(_current: &ReflectionProbe, size: Vec3) -> Result<Vec3, Light3DError> {
    if !size.is_finite() || size.min_element() <= 0.0 {
        return Err(Light3DError::SizeOutOfRange);
    }
    Ok(size)
}

pub fn apply_set_reflection_probe_size(target: &mut ReflectionProbe, size: Vec3) {
    target.size = size;
}

pub fn check_set_reflection_probe_radius(_current: &ReflectionProbe, radius: f32) -> Result<f32, Light3DError> {
    check_positive(radius, Light3DError::RadiusOutOfRange)
}

pub fn apply_set_reflection_probe_radius(target: &mut ReflectionProbe, radius: f32) {
    target.radius = radius;
}

pub fn check_set_reflection_probe_blend_distance(
    _current: &ReflectionProbe,
    blend_distance: f32,
) -> Result<f32, Light3DError> {
    check_non_negative(blend_distance, Light3DError::BlendDistanceOutOfRange)
}

pub fn apply_set_reflection_probe_blend_distance(target: &mut ReflectionProbe, blend_distance: f32) {
    target.blend_distance = blend_distance;
}

/// Set a [`ProbeVolume`]'s mode. Scripts cannot change bake layout at runtime.
pub fn set_probe_volume_mode(volume: &mut ProbeVolume, mode: ProbeVolumeMode) {
    volume.mode = mode;
}

/// Set a [`ProbeVolume`]'s size after validating it. Scripts cannot change
/// bake layout at runtime.
pub fn set_probe_volume_size(volume: &mut ProbeVolume, size: Vec3) -> Result<(), Light3DError> {
    let size = check_set_probe_volume_size(volume, size)?;
    apply_set_probe_volume_size(volume, size);
    Ok(())
}

/// Set a [`ProbeVolume`]'s probe spacing after validating it. Scripts cannot
/// change bake layout at runtime.
pub fn set_probe_volume_spacing(volume: &mut ProbeVolume, spacing: f32) -> Result<(), Light3DError> {
    let spacing = check_set_probe_volume_spacing(volume, spacing)?;
    apply_set_probe_volume_spacing(volume, spacing);
    Ok(())
}

pub fn check_set_probe_volume_size(_current: &ProbeVolume, size: Vec3) -> Result<Vec3, Light3DError> {
    if !size.is_finite() || size.min_element() <= 0.0 {
        return Err(Light3DError::SizeOutOfRange);
    }
    Ok(size)
}

pub fn apply_set_probe_volume_size(target: &mut ProbeVolume, size: Vec3) {
    target.size = size;
}

pub fn check_set_probe_volume_spacing(_current: &ProbeVolume, spacing: f32) -> Result<f32, Light3DError> {
    check_positive(spacing, Light3DError::SpacingOutOfRange)
}

pub fn apply_set_probe_volume_spacing(target: &mut ProbeVolume, spacing: f32) {
    target.spacing = spacing;
}

pub fn check_set_probe_volume_blend_distance(_current: &ProbeVolume, blend_distance: f32) -> Result<f32, Light3DError> {
    check_non_negative(blend_distance, Light3DError::BlendDistanceOutOfRange)
}

pub fn apply_set_probe_volume_blend_distance(target: &mut ProbeVolume, blend_distance: f32) {
    target.blend_distance = blend_distance;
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
