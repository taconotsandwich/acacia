//! Cross-crate engine plumbing for `acacia-cloth`.
//!
//! Pure `check_*` and infallible `apply_*` write helpers keep FFI exports
//! enforcing validation before modifying `Cloth`; `cloth_particles_mut` gives
//! other engine crates the simulated particles scripts never see.

use acacia_core::engine::ToScript;
use glam::Vec3;

use crate::cloth_data::{Cloth, ClothConfigError, ClothParticle};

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

fn check_finite_vec3(field: &'static str, value: Vec3) -> Result<Vec3, ClothConfigError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(ClothConfigError::NonFiniteVec3 { field })
    }
}

pub fn check_set_stretch_stiffness(_current: &Cloth, value: f32) -> Result<f32, ClothConfigError> {
    check_unit("stretch stiffness", value)
}

pub fn apply_set_stretch_stiffness(target: &mut Cloth, value: f32) {
    target.stretch_stiffness = value;
}

pub fn check_set_bend_stiffness(_current: &Cloth, value: f32) -> Result<f32, ClothConfigError> {
    check_unit("bend stiffness", value)
}

pub fn apply_set_bend_stiffness(target: &mut Cloth, value: f32) {
    target.bend_stiffness = value;
}

pub fn check_set_damping(_current: &Cloth, value: f32) -> Result<f32, ClothConfigError> {
    check_unit("damping", value)
}

pub fn apply_set_damping(target: &mut Cloth, value: f32) {
    target.damping = value;
}

pub fn check_set_external_acceleration(_current: &Cloth, value: Vec3) -> Result<Vec3, ClothConfigError> {
    check_finite_vec3("external acceleration", value)
}

pub fn apply_set_external_acceleration(target: &mut Cloth, value: Vec3) {
    target.external_acceleration = value.to_script();
}

pub fn check_set_gravity(_current: &Cloth, value: Vec3) -> Result<Vec3, ClothConfigError> {
    check_finite_vec3("gravity", value)
}

pub fn apply_set_gravity(target: &mut Cloth, value: Vec3) {
    target.gravity = value.to_script();
}

pub fn apply_set_use_gravity(target: &mut Cloth, value: bool) {
    target.use_gravity = value;
}

pub fn check_set_friction(_current: &Cloth, value: f32) -> Result<f32, ClothConfigError> {
    check_unit("friction", value)
}

pub fn apply_set_friction(target: &mut Cloth, value: f32) {
    target.friction = value;
}

pub fn check_set_self_collision_distance(_current: &Cloth, value: f32) -> Result<f32, ClothConfigError> {
    check_non_negative("self collision distance", value)
}

pub fn apply_set_self_collision_distance(target: &mut Cloth, value: f32) {
    target.self_collision_distance = value;
}

pub fn check_set_world_collision_distance(_current: &Cloth, value: f32) -> Result<f32, ClothConfigError> {
    check_non_negative("world collision distance", value)
}

pub fn apply_set_world_collision_distance(target: &mut Cloth, value: f32) {
    target.world_collision_distance = value;
}

pub fn check_set_solver_frequency(_current: &Cloth, value: u32) -> Result<u32, ClothConfigError> {
    if value == 0 {
        Err(ClothConfigError::ZeroSolverFrequency)
    } else {
        Ok(value)
    }
}

pub fn apply_set_solver_frequency(target: &mut Cloth, value: u32) {
    target.solver_frequency = value;
}

/// The cloth's simulated particles.
pub fn cloth_particles_mut(cloth: &mut Cloth) -> &mut Vec<ClothParticle> {
    &mut cloth.particles
}
