//! Cross-crate engine plumbing for `acacia-cloth`.
//!
//! Pure `check_*` and infallible `apply_*` write helpers keep FFI exports
//! enforcing validation before modifying `ClothData`.

use core::fmt;

use acacia_core::Entity;
use glam::Vec3;

use crate::cloth_data::{ClothCapsuleCollider, ClothData, ClothSkinningCoefficient, ClothSphereCollider};
use crate::generate::apply_pinning;

/// Validation error returned when tuning `ClothData` through engine helpers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClothConfigError {
    OutOfUnitInterval { field: &'static str, value: f32 },
    NegativeOrNonFinite { field: &'static str, value: f32 },
    NonPositiveOrNonFinite { field: &'static str, value: f32 },
    NonFiniteVec3 { field: &'static str },
    ZeroSolverFrequency,
}

impl fmt::Display for ClothConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfUnitInterval { field, value } => {
                write!(f, "{field} must be finite and in 0..=1, got {value}")
            }
            Self::NegativeOrNonFinite { field, value } => {
                write!(f, "{field} must be finite and non-negative, got {value}")
            }
            Self::NonPositiveOrNonFinite { field, value } => {
                write!(f, "{field} must be finite and greater than zero, got {value}")
            }
            Self::NonFiniteVec3 { field } => write!(f, "{field} must have finite components"),
            Self::ZeroSolverFrequency => write!(f, "solver frequency must be > 0"),
        }
    }
}

impl std::error::Error for ClothConfigError {}

fn check_unit(field: &'static str, value: f32) -> Result<f32, ClothConfigError> {
    if value.is_finite() && (0.0..=1.0).contains(&value) {
        Ok(value)
    } else {
        Err(ClothConfigError::OutOfUnitInterval { field, value })
    }
}

fn check_non_negative(field: &'static str, value: f32) -> Result<f32, ClothConfigError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(ClothConfigError::NegativeOrNonFinite { field, value })
    }
}

fn check_positive(field: &'static str, value: f32) -> Result<f32, ClothConfigError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(ClothConfigError::NonPositiveOrNonFinite { field, value })
    }
}

fn check_finite_vec3(field: &'static str, value: Vec3) -> Result<Vec3, ClothConfigError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(ClothConfigError::NonFiniteVec3 { field })
    }
}

pub fn check_set_stretch_stiffness(_current: &ClothData, value: f32) -> Result<f32, ClothConfigError> {
    check_unit("stretch stiffness", value)
}

pub fn apply_set_stretch_stiffness(target: &mut ClothData, value: f32) {
    target.stretch_stiffness = value;
}

pub fn check_set_bend_stiffness(_current: &ClothData, value: f32) -> Result<f32, ClothConfigError> {
    check_unit("bend stiffness", value)
}

pub fn apply_set_bend_stiffness(target: &mut ClothData, value: f32) {
    target.bend_stiffness = value;
}

pub fn check_set_damping(_current: &ClothData, value: f32) -> Result<f32, ClothConfigError> {
    check_unit("damping", value)
}

pub fn apply_set_damping(target: &mut ClothData, value: f32) {
    target.damping = value;
}

pub fn check_set_external_acceleration(_current: &ClothData, value: Vec3) -> Result<Vec3, ClothConfigError> {
    check_finite_vec3("external acceleration", value)
}

pub fn apply_set_external_acceleration(target: &mut ClothData, value: Vec3) {
    target.external_acceleration = value;
}

pub fn apply_set_use_gravity(target: &mut ClothData, value: bool) {
    target.use_gravity = value;
}

pub fn check_set_friction(_current: &ClothData, value: f32) -> Result<f32, ClothConfigError> {
    check_unit("friction", value)
}

pub fn apply_set_friction(target: &mut ClothData, value: f32) {
    target.friction = value;
}

pub fn check_set_self_collision_distance(_current: &ClothData, value: f32) -> Result<f32, ClothConfigError> {
    check_non_negative("self collision distance", value)
}

pub fn apply_set_self_collision_distance(target: &mut ClothData, value: f32) {
    target.self_collision_distance = value;
}

pub fn check_set_world_collision_distance(_current: &ClothData, value: f32) -> Result<f32, ClothConfigError> {
    check_non_negative("world collision distance", value)
}

pub fn apply_set_world_collision_distance(target: &mut ClothData, value: f32) {
    target.world_collision_distance = value;
}

pub fn check_set_solver_frequency(_current: &ClothData, value: u32) -> Result<u32, ClothConfigError> {
    if value == 0 {
        Err(ClothConfigError::ZeroSolverFrequency)
    } else {
        Ok(value)
    }
}

pub fn apply_set_solver_frequency(target: &mut ClothData, value: u32) {
    target.solver_frequency = value;
}

pub fn check_set_coefficients(
    _current: &ClothData,
    coefficients: Vec<ClothSkinningCoefficient>,
) -> Result<Vec<ClothSkinningCoefficient>, ClothConfigError> {
    for coeff in &coefficients {
        check_non_negative("max distance", coeff.max_distance)?;
        check_non_negative("collision sphere distance", coeff.collision_sphere_distance)?;
    }
    Ok(coefficients)
}

pub fn apply_set_coefficients(target: &mut ClothData, coefficients: Vec<ClothSkinningCoefficient>) {
    target.coefficients = coefficients;
    apply_pinning(target);
}

pub fn check_add_capsule_collider(
    _current: &ClothData,
    collider: ClothCapsuleCollider,
) -> Result<ClothCapsuleCollider, ClothConfigError> {
    check_finite_vec3("capsule start", collider.start)?;
    check_finite_vec3("capsule end", collider.end)?;
    check_positive("capsule radius", collider.radius)?;
    Ok(collider)
}

pub fn apply_add_capsule_collider(target: &mut ClothData, collider: ClothCapsuleCollider) {
    target.capsule_colliders.push(collider);
}

pub fn check_add_sphere_collider(
    _current: &ClothData,
    collider: ClothSphereCollider,
) -> Result<ClothSphereCollider, ClothConfigError> {
    check_finite_vec3("sphere center", collider.center)?;
    check_positive("sphere radius", collider.radius)?;
    Ok(collider)
}

pub fn apply_add_sphere_collider(target: &mut ClothData, collider: ClothSphereCollider) {
    target.sphere_colliders.push(collider);
}

pub fn apply_remove_collider(target: &mut ClothData, collider: Entity) {
    target.capsule_colliders.retain(|capsule| capsule.entity != collider);
    target.sphere_colliders.retain(|sphere| sphere.entity != collider);
}

pub fn apply_clear_colliders(target: &mut ClothData) {
    target.capsule_colliders.clear();
    target.sphere_colliders.clear();
}
