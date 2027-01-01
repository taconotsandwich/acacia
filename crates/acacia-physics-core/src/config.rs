//! Shared validation, timestep resolution, and settings serialization helpers.

use acacia_app::{PreparedSettingsApply, SettingsError};
use acacia_binary::Table;
use acacia_binary::Value;
use acacia_ecs::{FixedTimestep, Resource, World};
use serde::Deserialize;

/// Why a `Rigidbody2D` or `Rigidbody3D` setter or script call was refused.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum RigidbodyError {
    #[error("gravity_scale must be finite and non-negative, got {0}")]
    InvalidGravityScale(f32),
    #[error("linear_damping must be finite and non-negative, got {0}")]
    InvalidLinearDamping(f32),
    #[error("angular_damping must be finite and non-negative, got {0}")]
    InvalidAngularDamping(f32),
    #[error("mass_override must be finite and positive, got {0}")]
    InvalidMassOverride(f32),
    /// The node is dead or has no rigidbody.
    #[error("the node is dead or has no rigidbody")]
    MissingRigidbody,
    /// The app has no physics world, or does not expose the physics resource
    /// the call needs to scripts.
    #[error("the physics world is not in this app")]
    MissingPhysicsWorld,
    /// The named value has a component that is NaN or infinite.
    #[error("{0} must contain only finite values")]
    NotFinite(&'static str),
    /// The named rotation is the zero quaternion, which turns nothing.
    #[error("{0} must not be the zero quaternion")]
    ZeroRotation(&'static str),
}

/// Why a `Physics2D` or `Physics3D` call was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PhysicsError {
    /// The app has no such physics world, or does not expose the physics
    /// resource the call needs to scripts.
    #[error("the physics world is not in this app")]
    MissingPhysicsWorld,
    /// The named value has a component that is NaN or infinite.
    #[error("{0} must contain only finite values")]
    NotFinite(&'static str),
}

/// Validate fields shared by 2D and 3D physics configuration resources.
pub fn validate_base_config(
    gravity_finite: bool,
    fixed_timestep: f32,
    velocity_iterations: u32,
    position_iterations: u32,
) -> Result<(), SettingsError> {
    if !gravity_finite {
        return Err(SettingsError::InvalidValue {
            field: "gravity".to_string(),
            message: "all components must be finite".to_string(),
        });
    }
    if !fixed_timestep.is_finite() || !(1e-5..=0.1).contains(&fixed_timestep) {
        return Err(SettingsError::InvalidValue {
            field: "fixed_timestep".to_string(),
            message: "must be finite and between 0.00001 and 0.1".to_string(),
        });
    }
    for (field, iterations) in [
        ("velocity_iterations", velocity_iterations),
        ("position_iterations", position_iterations),
    ] {
        if !(1..=64).contains(&iterations) {
            return Err(SettingsError::InvalidValue {
                field: field.to_string(),
                message: "must be between 1 and 64".to_string(),
            });
        }
    }
    Ok(())
}

/// Validate a strictly positive finite float configuration field.
pub fn validate_positive_f32(field: &str, value: f32) -> Result<(), SettingsError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(SettingsError::InvalidValue {
            field: field.to_string(),
            message: "must be finite and greater than zero".to_string(),
        });
    }
    Ok(())
}

/// Validate a non-negative finite float configuration field.
pub fn validate_non_negative_f32(field: &str, value: f32) -> Result<(), SettingsError> {
    if !value.is_finite() || value < 0.0 {
        return Err(SettingsError::InvalidValue {
            field: field.to_string(),
            message: "must be finite and non-negative".to_string(),
        });
    }
    Ok(())
}

/// Resolve the simulation step delta, preferring `FixedTimestep` when present.
pub fn fixed_update_delta(
    config_name: &str,
    validate_result: Result<(), SettingsError>,
    fixed_timestep: f32,
    clock: Option<&FixedTimestep>,
) -> f32 {
    validate_result.unwrap_or_else(|error| panic!("invalid {config_name}: {error}"));
    let delta = clock.map(|clock| clock.fixed_delta_secs).unwrap_or(fixed_timestep);
    assert!(
        delta.is_finite() && (1e-5..=0.1).contains(&delta),
        "FixedTimestep.fixed_delta_secs must be finite and between 0.00001 and 0.1, found {delta}"
    );
    delta
}

/// Deserialize and validate a physics configuration from a settings value table.
pub fn load_config_from_table<T: for<'de> Deserialize<'de>>(
    table: &Table,
    validate: impl FnOnce(&T) -> Result<(), SettingsError>,
) -> Result<T, SettingsError> {
    let config: T = acacia_binary::from_value(acacia_binary::Value::Table(table.clone()))?;
    validate(&config)?;
    Ok(config)
}

/// Validate and prepare inserting a physics configuration resource into the world.
pub fn prepare_config_apply<T: Resource>(
    config: T,
    validate: impl FnOnce(&T) -> Result<(), SettingsError>,
) -> Result<PreparedSettingsApply, SettingsError> {
    validate(&config)?;
    Ok(Box::new(move |world: &mut World| {
        world.insert_resource(config);
    }))
}

pub fn gravity_to_value_array(components: &[f32]) -> Value {
    Value::Array(components.iter().map(|&c| Value::Float(c as f64)).collect())
}
