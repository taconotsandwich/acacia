//! Cross-crate engine plumbing for `acacia-physics3d`.
//!
//! Pure `check_*` and infallible `apply_*` write helpers keep Rust setters and
//! C ABI exports enforcing the same validation rules without side effects.

use acacia_core::engine::ToGlam;
use acacia_core::{BodyType, Entity, PhysicsEventPhase};
use acacia_ecs::transform3d::Transform3D;
use acacia_physics_core::RigidbodyError;
use glam::{BVec3, Vec3};
use smallvec::SmallVec;

use crate::components::Rigidbody3D;
use crate::events::{CollisionEvent3D, ContactPoint3D};
use crate::queries::{PhysicsQueryFilter3D, QueryTriggerMode3D};
use crate::resources::settings::PhysicsSettings3D;

pub fn check_set_gravity_scale(_current: &Rigidbody3D, value: f32) -> Result<f32, RigidbodyError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(RigidbodyError::InvalidGravityScale(value))
    }
}

pub fn apply_set_gravity_scale(target: &mut Rigidbody3D, value: f32) {
    target.set_gravity_scale(value);
}

pub fn check_set_linear_damping(_current: &Rigidbody3D, value: f32) -> Result<f32, RigidbodyError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(RigidbodyError::InvalidLinearDamping(value))
    }
}

pub fn apply_set_linear_damping(target: &mut Rigidbody3D, value: f32) {
    target.set_linear_damping(value);
}

pub fn check_set_angular_damping(_current: &Rigidbody3D, value: f32) -> Result<f32, RigidbodyError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(RigidbodyError::InvalidAngularDamping(value))
    }
}

pub fn apply_set_angular_damping(target: &mut Rigidbody3D, value: f32) {
    target.set_angular_damping(value);
}

pub fn check_set_mass_override(_current: &Rigidbody3D, value: Option<f32>) -> Result<Option<f32>, RigidbodyError> {
    match value {
        None => Ok(None),
        Some(mass) if mass.is_finite() && mass > 0.0 => Ok(Some(mass)),
        Some(mass) => Err(RigidbodyError::InvalidMassOverride(mass)),
    }
}

pub fn apply_set_mass_override(target: &mut Rigidbody3D, value: Option<f32>) {
    target.set_mass_override(value);
}

pub fn apply_set_body_type(target: &mut Rigidbody3D, value: BodyType) {
    target.set_body_type(value);
}

pub fn apply_set_freeze_rotation(target: &mut Rigidbody3D, value: BVec3) {
    target.set_freeze_rotation(value);
}

pub fn apply_set_freeze_position(target: &mut Rigidbody3D, value: BVec3) {
    target.set_freeze_position(value);
}

pub fn apply_set_ccd_enabled(target: &mut Rigidbody3D, value: bool) {
    target.set_ccd_enabled(value);
}

pub fn check_set_rigidbody_3d(current: &Rigidbody3D, next: Rigidbody3D) -> Result<Rigidbody3D, RigidbodyError> {
    check_set_gravity_scale(current, next.gravity_scale())?;
    check_set_linear_damping(current, next.linear_damping())?;
    check_set_angular_damping(current, next.angular_damping())?;
    check_set_mass_override(current, next.mass_override())?;
    Ok(next)
}

pub fn apply_set_rigidbody_3d(target: &mut Rigidbody3D, next: Rigidbody3D) {
    *target = next;
}

/// Byte offsets of `Rigidbody3D` fields used by native plugin layout checks.
pub fn rigidbody_3d_field_offsets() -> (usize, usize) {
    Rigidbody3D::field_offsets()
}

/// The mass a rigidbody reads as before its body is built: its mass
/// override, or 1.
pub fn unbuilt_mass(rigidbody: &Rigidbody3D) -> f32 {
    rigidbody.mass_override().unwrap_or(1.0)
}

/// The center of mass a rigidbody reads as before its body is built: the
/// local position of its node, or the origin when the node has no transform.
pub fn unbuilt_center_of_mass(transform: Option<&Transform3D>) -> Vec3 {
    transform.map_or(Vec3::ZERO, |transform| transform.local_position().to_glam())
}

/// Construct a [`CollisionEvent3D`] from backend contact storage without
/// exposing `smallvec` on the script API.
pub fn collision_event_3d(
    entity_a: Entity,
    entity_b: Entity,
    phase: PhysicsEventPhase,
    contacts: SmallVec<[ContactPoint3D; 4]>,
    total_normal_impulse: f32,
    total_tangent_impulse: Vec3,
    relative_velocity: Vec3,
) -> CollisionEvent3D {
    CollisionEvent3D::from_parts(
        entity_a,
        entity_b,
        phase,
        contacts,
        total_normal_impulse,
        total_tangent_impulse,
        relative_velocity,
    )
}

/// Byte offset of `CollisionEvent3D`'s contact buffer for plugin layout checks.
pub fn collision_event_3d_contacts_offset() -> usize {
    CollisionEvent3D::contacts_offset()
}

/// `filter` with [`QueryTriggerMode3D::UseGlobal`] resolved against
/// `settings`: it collides with triggers when
/// [`PhysicsSettings3D::queries_hit_triggers`] is on, or when there are no
/// settings, and ignores them otherwise. Every other field passes through.
///
/// The C ABI and the Rust script queries both resolve a filter here, so a
/// query from C# and one from Rust see triggers the same way.
pub fn resolve_query_filter_3d(
    filter: PhysicsQueryFilter3D,
    settings: Option<&PhysicsSettings3D>,
) -> PhysicsQueryFilter3D {
    let trigger_mode = match filter.trigger_mode {
        QueryTriggerMode3D::UseGlobal if settings.is_none_or(|settings| settings.queries_hit_triggers) => {
            QueryTriggerMode3D::Collide
        }
        QueryTriggerMode3D::UseGlobal => QueryTriggerMode3D::Ignore,
        mode => mode,
    };
    PhysicsQueryFilter3D { trigger_mode, ..filter }
}

#[cfg(test)]
#[path = "tests/engine/mod.rs"]
mod tests;
