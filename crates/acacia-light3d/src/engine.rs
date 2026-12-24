//! Engine-facing validation, decode, capture, and write helpers for 3D
//! lighting components and baked lighting assets.

use acacia_binary::BinaryError;
use acacia_core::Entity;
use acacia_ecs::World;
use glam::{Vec2, Vec3};

use crate::area::{DiscLight, RectLight};
use crate::bake_profile::LightingBakeProfile;
use crate::components::{AtmosphereLight, DirectionalLight3D, PointLight3D, SpotLight};
use crate::lightmap_data::LightmapData;
use crate::probe_volume::{ProbeVolume, ProbeVolumeMode};
use crate::probe_volume_data::{ProbeVolumeData, ProbeVolumeSample};
use crate::reflection::{ReflectionProbe, ReflectionProbeInfluence, ReflectionProbeMode, ReflectionProbeUpdate};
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
    #[error("invalid LightType")]
    InvalidLightType,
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

/// Validated 3D light payload ready to apply to an entity.
#[derive(Debug, Clone, PartialEq)]
pub enum ValidatedLight3D {
    Directional(DirectionalLight3D),
    Point(PointLight3D),
    Spot(SpotLight),
    Rect(RectLight),
    Disc(DiscLight),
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

/// Validate a [`DirectionalLight3D`] payload.
pub fn check_directional_light_3d(
    atmosphere_light: AtmosphereLight,
    color: Vec3,
    intensity: f32,
    casts_shadows: bool,
    contact_shadows: bool,
    angular_diameter: f32,
    shadow_resolution: u32,
) -> Result<ValidatedLight3D, Light3DWriteError> {
    let color = check_color(color)?;
    let intensity = check_non_negative(intensity, "light intensity")?;
    let shadow_resolution = check_shadow_resolution(shadow_resolution)?;
    let angular_diameter = check_non_negative(angular_diameter, "light angular diameter")?;
    if angular_diameter > 180.0 {
        return Err(Light3DWriteError::AngularDiameterTooLarge);
    }
    Ok(ValidatedLight3D::Directional(DirectionalLight3D {
        atmosphere_light,
        color,
        intensity,
        casts_shadows,
        contact_shadows,
        angular_diameter,
        shadow_resolution,
    }))
}

/// Validate a [`PointLight3D`] payload.
pub fn check_point_light_3d(
    color: Vec3,
    intensity: f32,
    range: f32,
    casts_shadows: bool,
    contact_shadows: bool,
    source_radius: f32,
    shadow_resolution: u32,
) -> Result<ValidatedLight3D, Light3DWriteError> {
    let color = check_color(color)?;
    let intensity = check_non_negative(intensity, "light intensity")?;
    let shadow_resolution = check_shadow_resolution(shadow_resolution)?;
    let source_radius = check_non_negative(source_radius, "light source radius")?;
    let range = check_positive(range, "light range")?;
    Ok(ValidatedLight3D::Point(PointLight3D {
        color,
        intensity,
        range,
        casts_shadows,
        contact_shadows,
        source_radius,
        shadow_resolution,
    }))
}

/// Validate a [`SpotLight`] payload.
#[allow(clippy::too_many_arguments)]
pub fn check_spot_light(
    color: Vec3,
    intensity: f32,
    range: f32,
    inner_angle: f32,
    outer_angle: f32,
    casts_shadows: bool,
    contact_shadows: bool,
    source_radius: f32,
    shadow_resolution: u32,
) -> Result<ValidatedLight3D, Light3DWriteError> {
    let color = check_color(color)?;
    let intensity = check_non_negative(intensity, "light intensity")?;
    let shadow_resolution = check_shadow_resolution(shadow_resolution)?;
    let source_radius = check_non_negative(source_radius, "light source radius")?;
    let range = check_positive(range, "light range")?;
    let inner_angle = check_spot_angle(inner_angle, "spot light inner angle")?;
    let outer_angle = check_spot_angle(outer_angle, "spot light outer angle")?;
    if inner_angle > outer_angle {
        return Err(Light3DWriteError::InnerAngleExceedsOuter);
    }
    Ok(ValidatedLight3D::Spot(SpotLight {
        color,
        intensity,
        range,
        inner_angle,
        outer_angle,
        casts_shadows,
        contact_shadows,
        source_radius,
        shadow_resolution,
    }))
}

/// Validate a [`RectLight`] payload.
pub fn check_rect_light(
    color: Vec3,
    intensity: f32,
    size: Vec2,
    casts_shadows: bool,
    contact_shadows: bool,
    source_radius: f32,
    shadow_resolution: u32,
) -> Result<ValidatedLight3D, Light3DWriteError> {
    let color = check_color(color)?;
    let intensity = check_non_negative(intensity, "light intensity")?;
    let shadow_resolution = check_shadow_resolution(shadow_resolution)?;
    check_non_negative(source_radius, "light source radius")?;
    let size_x = check_positive(size.x, "rect light width")?;
    let size_y = check_positive(size.y, "rect light height")?;
    Ok(ValidatedLight3D::Rect(RectLight {
        color,
        intensity,
        size: Vec2::new(size_x, size_y),
        casts_shadows,
        contact_shadows,
        shadow_resolution,
    }))
}

/// Validate a [`DiscLight`] payload.
pub fn check_disc_light(
    color: Vec3,
    intensity: f32,
    radius: f32,
    casts_shadows: bool,
    contact_shadows: bool,
    source_radius: f32,
    shadow_resolution: u32,
) -> Result<ValidatedLight3D, Light3DWriteError> {
    let color = check_color(color)?;
    let intensity = check_non_negative(intensity, "light intensity")?;
    let shadow_resolution = check_shadow_resolution(shadow_resolution)?;
    check_non_negative(source_radius, "light source radius")?;
    let radius = check_positive(radius, "disc light radius")?;
    Ok(ValidatedLight3D::Disc(DiscLight {
        color,
        intensity,
        radius,
        casts_shadows,
        contact_shadows,
        shadow_resolution,
    }))
}

/// Apply a validated 3D light component to `entity`.
pub fn apply_light_3d(world: &mut World, entity: Entity, light: ValidatedLight3D) {
    match light {
        ValidatedLight3D::Directional(component) => {
            world.add_component(entity, component);
        }
        ValidatedLight3D::Point(component) => {
            world.add_component(entity, component);
        }
        ValidatedLight3D::Spot(component) => {
            world.add_component(entity, component);
        }
        ValidatedLight3D::Rect(component) => {
            world.add_component(entity, component);
        }
        ValidatedLight3D::Disc(component) => {
            world.add_component(entity, component);
        }
    }
}

/// Validate a [`ReflectionProbe`] payload.
#[allow(clippy::too_many_arguments)]
pub fn check_reflection_probe(
    mode: ReflectionProbeMode,
    update: ReflectionProbeUpdate,
    time_sliced: bool,
    influence: ReflectionProbeInfluence,
    center: Vec3,
    size: Vec3,
    radius: f32,
    blend_distance: f32,
    box_projection: bool,
    importance: i32,
    culling_mask: u32,
) -> Result<ReflectionProbe, Light3DWriteError> {
    if !center.is_finite()
        || !size.is_finite()
        || size.min_element() <= 0.0
        || !radius.is_finite()
        || radius <= 0.0
        || !blend_distance.is_finite()
        || blend_distance < 0.0
    {
        return Err(Light3DWriteError::InvalidReflectionProbe);
    }
    Ok(ReflectionProbe {
        mode,
        update,
        time_sliced,
        influence,
        center,
        size,
        radius,
        blend_distance,
        box_projection,
        importance,
        culling_mask,
    })
}

/// Validate a [`ProbeVolume`] payload.
pub fn check_probe_volume(
    mode: ProbeVolumeMode,
    size: Vec3,
    spacing: f32,
    blend_distance: f32,
    priority: i32,
) -> Result<ProbeVolume, Light3DWriteError> {
    let volume = ProbeVolume {
        mode,
        size,
        spacing,
        blend_distance,
        priority,
    };
    if !volume.is_valid() {
        return Err(Light3DWriteError::InvalidProbeVolume);
    }
    Ok(volume)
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
