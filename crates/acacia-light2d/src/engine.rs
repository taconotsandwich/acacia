//! Engine-facing validated `check_*` / `apply_*` writes for 2D lighting
//! components.

use glam::{Vec2, Vec3};

use crate::components::{AmbientLight, DirectionalLight2D, PointLight2D, ShadowCaster};

/// Validation failure for a 2D lighting component write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Light2DWriteError {
    #[error("{0} must be finite and in 0..=1")]
    ColorChannelOutOfRange(&'static str),
    #[error("{0} must be finite and non-negative")]
    NegativeOrNonFinite(&'static str),
    #[error("{0} must be finite and positive")]
    NonPositiveOrNonFinite(&'static str),
    #[error("2D directional light direction must be finite")]
    NonFiniteDirection,
    #[error("2D directional light direction must not be zero")]
    ZeroDirection,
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

/// Check a replacement [`PointLight2D`] for an existing component.
pub fn check_replace_point_light_2d(
    _current: &PointLight2D,
    next: PointLight2D,
) -> Result<PointLight2D, Light2DWriteError> {
    check_color(next.color)?;
    check_non_negative(next.intensity, "2D light intensity")?;
    check_positive(next.radius, "2D point light radius")?;
    check_positive(next.falloff, "2D point light falloff")?;
    Ok(next)
}

/// Replace `target` with a validated [`PointLight2D`].
pub fn apply_replace_point_light_2d(target: &mut PointLight2D, validated: PointLight2D) {
    *target = validated;
}

/// Check a replacement [`DirectionalLight2D`] for an existing component.
pub fn check_replace_directional_light_2d(
    _current: &DirectionalLight2D,
    next: DirectionalLight2D,
) -> Result<DirectionalLight2D, Light2DWriteError> {
    check_color(next.color)?;
    check_non_negative(next.intensity, "2D light intensity")?;
    if !next.direction.x.is_finite() || !next.direction.y.is_finite() {
        return Err(Light2DWriteError::NonFiniteDirection);
    }
    let len_sq = next.direction.length_squared();
    if !len_sq.is_finite() || len_sq <= 0.0 {
        return Err(Light2DWriteError::ZeroDirection);
    }
    Ok(next)
}

/// Replace `target` with a validated [`DirectionalLight2D`].
pub fn apply_replace_directional_light_2d(target: &mut DirectionalLight2D, validated: DirectionalLight2D) {
    *target = validated;
}

/// Check a replacement [`AmbientLight`] for an existing component.
pub fn check_replace_ambient_light(
    _current: &AmbientLight,
    next: AmbientLight,
) -> Result<AmbientLight, Light2DWriteError> {
    check_color(next.color)?;
    check_non_negative(next.intensity, "2D light intensity")?;
    Ok(next)
}

/// Replace `target` with a validated [`AmbientLight`].
pub fn apply_replace_ambient_light(target: &mut AmbientLight, validated: AmbientLight) {
    *target = validated;
}

/// Apply a replacement polygon shape to a [`ShadowCaster`].
pub fn apply_set_shadow_caster_shape(caster: &mut ShadowCaster, shape: Vec<Vec2>) {
    caster.shape = shape;
}

#[cfg(test)]
#[path = "tests/engine.rs"]
mod tests;
