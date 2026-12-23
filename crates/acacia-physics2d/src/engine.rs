//! Cross-crate engine plumbing for `acacia-physics2d`.
//!
//! Pure `check_*` and infallible `apply_*` write helpers keep Rust setters and
//! C ABI exports enforcing the same validation rules without side effects.

use acacia_core::{BodyType, Entity, PhysicsEventPhase};
use acacia_physics_core::RigidbodyError;
use glam::{BVec2, Vec2};
use smallvec::SmallVec;

use crate::components::{Interpolation, Rigidbody2D};

/// Fewest points an edge shape needs: one segment.
pub const EDGE_MIN_POINTS: usize = 2;

/// Whether `points` form a usable edge polyline: at least [`EDGE_MIN_POINTS`]
/// points, every coordinate finite. The C ABI and the backend both apply this
/// rule.
pub fn is_valid_edge(points: &[Vec2]) -> bool {
    points.len() >= EDGE_MIN_POINTS && points.iter().all(|point| point.is_finite())
}
use crate::events::{CollisionEvent2D, ContactPoint2D};

pub fn check_set_gravity_scale(_current: &Rigidbody2D, value: f32) -> Result<f32, RigidbodyError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(RigidbodyError::InvalidGravityScale(value))
    }
}

pub fn apply_set_gravity_scale(target: &mut Rigidbody2D, value: f32) {
    target.set_gravity_scale(value);
}

pub fn check_set_linear_damping(_current: &Rigidbody2D, value: f32) -> Result<f32, RigidbodyError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(RigidbodyError::InvalidLinearDamping(value))
    }
}

pub fn apply_set_linear_damping(target: &mut Rigidbody2D, value: f32) {
    target.set_linear_damping(value);
}

pub fn check_set_angular_damping(_current: &Rigidbody2D, value: f32) -> Result<f32, RigidbodyError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(RigidbodyError::InvalidAngularDamping(value))
    }
}

pub fn apply_set_angular_damping(target: &mut Rigidbody2D, value: f32) {
    target.set_angular_damping(value);
}

pub fn check_set_mass_override(_current: &Rigidbody2D, value: Option<f32>) -> Result<Option<f32>, RigidbodyError> {
    match value {
        None => Ok(None),
        Some(mass) if mass.is_finite() && mass > 0.0 => Ok(Some(mass)),
        Some(mass) => Err(RigidbodyError::InvalidMassOverride(mass)),
    }
}

pub fn apply_set_mass_override(target: &mut Rigidbody2D, value: Option<f32>) {
    target.set_mass_override(value);
}

pub fn apply_set_body_type(target: &mut Rigidbody2D, value: BodyType) {
    target.set_body_type(value);
}

pub fn apply_set_freeze_rotation(target: &mut Rigidbody2D, value: bool) {
    target.set_freeze_rotation(value);
}

pub fn apply_set_freeze_position(target: &mut Rigidbody2D, value: BVec2) {
    target.set_freeze_position(value);
}

pub fn apply_set_ccd_enabled(target: &mut Rigidbody2D, value: bool) {
    target.set_ccd_enabled(value);
}

pub fn apply_set_world_id(target: &mut Rigidbody2D, value: u32) {
    target.set_world_id(value);
}

pub fn apply_set_interpolation(target: &mut Rigidbody2D, value: Interpolation) {
    target.set_interpolation(value);
}

pub fn check_set_rigidbody_2d(current: &Rigidbody2D, next: Rigidbody2D) -> Result<Rigidbody2D, RigidbodyError> {
    check_set_gravity_scale(current, next.gravity_scale())?;
    check_set_linear_damping(current, next.linear_damping())?;
    check_set_angular_damping(current, next.angular_damping())?;
    check_set_mass_override(current, next.mass_override())?;
    Ok(next)
}

pub fn apply_set_rigidbody_2d(target: &mut Rigidbody2D, next: Rigidbody2D) {
    *target = next;
}

/// Construct a [`CollisionEvent2D`] from backend contact storage without
/// exposing `smallvec` on the script API.
pub fn collision_event_2d(
    entity_a: Entity,
    entity_b: Entity,
    phase: PhysicsEventPhase,
    contacts: SmallVec<[ContactPoint2D; 4]>,
    total_normal_impulse: f32,
    total_tangent_impulse: f32,
    relative_velocity: Vec2,
) -> CollisionEvent2D {
    CollisionEvent2D::from_parts(
        entity_a,
        entity_b,
        phase,
        contacts,
        total_normal_impulse,
        total_tangent_impulse,
        relative_velocity,
    )
}

#[cfg(test)]
#[path = "tests/engine/mod.rs"]
mod tests;
