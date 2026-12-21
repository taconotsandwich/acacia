//! Engine-facing validated `check_*` / `apply_*` writes for 2D lighting
//! components.

use core::fmt;

use acacia_core::Entity;
use acacia_ecs::World;
use glam::{Vec2, Vec3};

use crate::components::{AmbientLight, DirectionalLight2D, PointLight2D, ShadowCaster};

/// Validation failure for a 2D lighting component write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Light2DWriteError {
    InvalidLightType,
    ColorChannelOutOfRange(&'static str),
    NegativeOrNonFinite(&'static str),
    NonPositiveOrNonFinite(&'static str),
    NonFiniteDirection,
    ZeroDirection,
}

impl fmt::Display for Light2DWriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLightType => f.write_str("invalid Light2DType"),
            Self::ColorChannelOutOfRange(field) => write!(f, "{field} must be finite and in 0..=1"),
            Self::NegativeOrNonFinite(field) => write!(f, "{field} must be finite and non-negative"),
            Self::NonPositiveOrNonFinite(field) => write!(f, "{field} must be finite and positive"),
            Self::NonFiniteDirection => f.write_str("2D directional light direction must be finite"),
            Self::ZeroDirection => f.write_str("2D directional light direction must not be zero"),
        }
    }
}

impl std::error::Error for Light2DWriteError {}

/// Validated 2D light payload ready to apply to an entity.
#[derive(Debug, Clone, PartialEq)]
pub enum ValidatedLight2D {
    Point(PointLight2D),
    Directional(DirectionalLight2D),
    Ambient(AmbientLight),
}

fn check_unit(value: f32, field: &'static str) -> Result<f32, Light2DWriteError> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(Light2DWriteError::ColorChannelOutOfRange(field));
    }
    Ok(value)
}

fn check_color(color: Vec3) -> Result<Vec3, Light2DWriteError> {
    check_unit(color.x, "2D light color red")?;
    check_unit(color.y, "2D light color green")?;
    check_unit(color.z, "2D light color blue")?;
    Ok(color)
}

fn check_non_negative(value: f32, field: &'static str) -> Result<f32, Light2DWriteError> {
    if !value.is_finite() || value < 0.0 {
        return Err(Light2DWriteError::NegativeOrNonFinite(field));
    }
    Ok(value)
}

fn check_positive(value: f32, field: &'static str) -> Result<f32, Light2DWriteError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(Light2DWriteError::NonPositiveOrNonFinite(field));
    }
    Ok(value)
}

/// Validate a [`PointLight2D`] payload.
pub fn check_point_light_2d(
    color: Vec3,
    intensity: f32,
    radius: f32,
    falloff: f32,
) -> Result<ValidatedLight2D, Light2DWriteError> {
    let color = check_color(color)?;
    let intensity = check_non_negative(intensity, "2D light intensity")?;
    let radius = check_positive(radius, "2D point light radius")?;
    let falloff = check_positive(falloff, "2D point light falloff")?;
    Ok(ValidatedLight2D::Point(PointLight2D {
        color,
        intensity,
        radius,
        falloff,
    }))
}

/// Validate a [`DirectionalLight2D`] payload.
pub fn check_directional_light_2d(
    color: Vec3,
    intensity: f32,
    direction: Vec2,
) -> Result<ValidatedLight2D, Light2DWriteError> {
    let color = check_color(color)?;
    let intensity = check_non_negative(intensity, "2D light intensity")?;
    if !direction.x.is_finite() || !direction.y.is_finite() {
        return Err(Light2DWriteError::NonFiniteDirection);
    }
    let len_sq = direction.length_squared();
    if !len_sq.is_finite() || len_sq <= 0.0 {
        return Err(Light2DWriteError::ZeroDirection);
    }
    Ok(ValidatedLight2D::Directional(DirectionalLight2D {
        color,
        intensity,
        direction,
    }))
}

/// Validate an [`AmbientLight`] payload.
pub fn check_ambient_light(color: Vec3, intensity: f32) -> Result<ValidatedLight2D, Light2DWriteError> {
    let color = check_color(color)?;
    let intensity = check_non_negative(intensity, "2D light intensity")?;
    Ok(ValidatedLight2D::Ambient(AmbientLight { color, intensity }))
}

/// Apply a validated 2D light component to `entity`.
pub fn apply_light_2d(world: &mut World, entity: Entity, light: ValidatedLight2D) {
    match light {
        ValidatedLight2D::Point(component) => {
            world.add_component(entity, component);
        }
        ValidatedLight2D::Directional(component) => {
            world.add_component(entity, component);
        }
        ValidatedLight2D::Ambient(component) => {
            world.add_component(entity, component);
        }
    }
}

/// Apply a replacement polygon shape to a [`ShadowCaster`].
pub fn apply_set_shadow_caster_shape(caster: &mut ShadowCaster, shape: Vec<Vec2>) {
    caster.shape = shape;
}
