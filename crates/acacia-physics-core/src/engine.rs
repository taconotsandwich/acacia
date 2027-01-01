//! Cross-crate engine plumbing for `acacia-physics-core`.
//!
//! The range checks the Rust setters, the C ABI exports and the dimension
//! crates share, and the writes engine code makes to components past their
//! setters.

use crate::character::{CharacterController, CharacterControllerError, CharacterShape};
use crate::collider::{Collider, ColliderError};
use crate::events::ContactPoint;
use crate::joint::{Joint, JointError, JointMotor};
use crate::math::PhysicsVector;

/// A collider shape that knows which of its fields are out of range.
pub trait CheckShape {
    fn check_shape(&self) -> Result<(), ColliderError>;
}

/// A joint kind that knows which of its fields are out of range.
pub trait CheckJointKind {
    fn check_kind(&self) -> Result<(), JointError>;
}

/// Whether `value` is finite and greater than zero.
pub fn is_positive(value: f32) -> bool {
    value.is_finite() && value > 0.0
}

/// Whether `value` is finite and not below zero.
pub fn is_non_negative(value: f32) -> bool {
    value.is_finite() && value >= 0.0
}

/// `Ok` when `valid`, else the refusal of a shape field.
pub fn shape_field(valid: bool, rule: &'static str) -> Result<(), ColliderError> {
    if valid {
        Ok(())
    } else {
        Err(ColliderError::InvalidShape(rule))
    }
}

/// `Ok` when `valid`, else the refusal of a joint kind field.
pub fn kind_field(valid: bool, rule: &'static str) -> Result<(), JointError> {
    if valid {
        Ok(())
    } else {
        Err(JointError::InvalidKind(rule))
    }
}

/// Check the limits of a joint axis: finite, the lower one first.
pub fn check_limits(limits: Option<(f32, f32)>) -> Result<(), JointError> {
    kind_field(
        limits.is_none_or(|(min, max)| min.is_finite() && max.is_finite() && min <= max),
        "limits must be finite, the minimum not above the maximum",
    )
}

/// Check the motor of a joint axis.
pub fn check_motor(motor: Option<&JointMotor>) -> Result<(), JointError> {
    kind_field(
        motor.is_none_or(JointMotor::is_valid),
        "motor targets must be finite; stiffness, damping and max_force finite and non-negative",
    )
}

pub fn check_friction(value: f32) -> Result<f32, ColliderError> {
    if (0.0..=1.0).contains(&value) {
        Ok(value)
    } else {
        Err(ColliderError::InvalidFriction(value))
    }
}

pub fn check_restitution(value: f32) -> Result<f32, ColliderError> {
    if (0.0..=1.0).contains(&value) {
        Ok(value)
    } else {
        Err(ColliderError::InvalidRestitution(value))
    }
}

pub fn check_offset<V: PhysicsVector>(value: V) -> Result<V, ColliderError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(ColliderError::InvalidOffset)
    }
}

pub fn check_density(value: f32) -> Result<f32, ColliderError> {
    if is_positive(value) {
        Ok(value)
    } else {
        Err(ColliderError::InvalidDensity(value))
    }
}

pub fn check_contact_skin(value: f32) -> Result<f32, ColliderError> {
    if is_non_negative(value) {
        Ok(value)
    } else {
        Err(ColliderError::InvalidContactSkin(value))
    }
}

pub fn check_anchor<V: PhysicsVector>(name: &'static str, value: V) -> Result<V, JointError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(JointError::InvalidAnchor(name))
    }
}

pub fn check_break_force(value: Option<f32>) -> Result<Option<f32>, JointError> {
    match value {
        Some(force) if !is_non_negative(force) => Err(JointError::InvalidBreakForce(force)),
        value => Ok(value),
    }
}

pub fn check_break_torque(value: Option<f32>) -> Result<Option<f32>, JointError> {
    match value {
        Some(torque) if !is_non_negative(torque) => Err(JointError::InvalidBreakTorque(torque)),
        value => Ok(value),
    }
}

pub fn check_character_shape<V: PhysicsVector>(value: &CharacterShape<V>) -> Result<(), CharacterControllerError> {
    let refused = match value {
        CharacterShape::Capsule { half_height, radius } => (!is_non_negative(*half_height) || !is_positive(*radius))
            .then_some("a capsule needs a finite, non-negative half height and a finite, positive radius"),
        CharacterShape::Box { half_extents } => {
            (!half_extents.is_all_positive()).then_some("a box needs finite, positive half extents")
        }
    };
    refused.map_or(Ok(()), |rule| Err(CharacterControllerError::InvalidShape(rule)))
}

pub fn check_skin_width(value: f32) -> Result<f32, CharacterControllerError> {
    if is_positive(value) {
        Ok(value)
    } else {
        Err(CharacterControllerError::InvalidSkinWidth(value))
    }
}

pub fn check_slope_limit(value: f32) -> Result<f32, CharacterControllerError> {
    if is_non_negative(value) {
        Ok(value)
    } else {
        Err(CharacterControllerError::InvalidSlopeLimit(value))
    }
}

pub fn check_step_height(value: f32) -> Result<f32, CharacterControllerError> {
    if is_non_negative(value) {
        Ok(value)
    } else {
        Err(CharacterControllerError::InvalidStepHeight(value))
    }
}

pub fn check_snap_to_ground(value: f32) -> Result<f32, CharacterControllerError> {
    if is_non_negative(value) {
        Ok(value)
    } else {
        Err(CharacterControllerError::InvalidSnapToGround(value))
    }
}

pub fn check_max_iterations(value: u32) -> Result<u32, CharacterControllerError> {
    if value > 0 {
        Ok(value)
    } else {
        Err(CharacterControllerError::InvalidMaxIterations)
    }
}

/// Give `target` every setting of `source` but its shape. A C ABI write
/// builds `source` through the setters, which checked it.
pub fn copy_collider_surface<V: PhysicsVector, S>(target: &mut Collider<V, S>, source: &Collider<V, S>) {
    target.copy_surface(source);
}

/// Give `target` every setting of `source`. The mark of a broken joint stays
/// as it is.
pub fn copy_joint_settings<V: PhysicsVector, J: Clone>(target: &mut Joint<V, J>, source: &Joint<V, J>) {
    let broken = target.broken;
    *target = source.clone();
    target.broken = broken;
}

/// Mark `joint` broken: the physics step removes its constraint once force or
/// torque exceed a break limit. Nothing clears the mark, so a broken joint is
/// never rebuilt.
pub fn break_joint<V: PhysicsVector, J>(joint: &mut Joint<V, J>) {
    joint.broken = true;
}

/// Give `target` the shape `shape`, which the caller has checked.
pub fn apply_set_shape<V: PhysicsVector, S>(target: &mut Collider<V, S>, shape: S) {
    target.shape = shape;
}

/// Give `target` a surface whose owner checked `friction` and `restitution`
/// by its own rule.
pub fn apply_set_surface<V: PhysicsVector, S>(target: &mut Collider<V, S>, friction: f32, restitution: f32) {
    target.friction = friction;
    target.restitution = restitution;
}

/// Set the skin width, which [`check_skin_width`] accepted.
pub fn apply_set_skin_width<V: PhysicsVector>(target: &mut CharacterController<V>, value: f32) {
    target.skin_width = value;
}

/// Set the slope limit, which [`check_slope_limit`] accepted.
pub fn apply_set_slope_limit<V: PhysicsVector>(target: &mut CharacterController<V>, value: f32) {
    target.slope_limit = value;
}

/// Set the step height, which [`check_step_height`] accepted.
pub fn apply_set_step_height<V: PhysicsVector>(target: &mut CharacterController<V>, value: f32) {
    target.step_height = value;
}

/// A [`ContactPoint`]; only the engine builds one.
pub fn contact_point<V>(position: V, normal: V, penetration: f32, normal_impulse: f32) -> ContactPoint<V> {
    ContactPoint {
        position,
        normal,
        penetration,
        normal_impulse,
    }
}
