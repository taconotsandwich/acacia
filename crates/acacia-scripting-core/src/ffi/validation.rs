//! Numeric, vector, unit-interval, and boolean argument validators for FFI
//! exports.
//!
//! Every validator records a diagnostic via [`set_last_error`] and fails with
//! [`StatusCode::InvalidArgument`].

use acacia_core::engine::ToGlam;
use acacia_core::{Quaternion, Vector2, Vector3};

use crate::error_buffer::set_last_error;
use crate::status::StatusCode;

/// Sets `message` as the last error and returns `Err(StatusCode::InvalidArgument)`.
pub fn invalid_arg<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

/// Requires `value` to be finite.
pub fn require_finite(value: f32, name: &str) -> Result<f32, StatusCode> {
    if value.is_finite() {
        Ok(value)
    } else {
        invalid_arg(&format!("{name} must be finite"))
    }
}

/// Requires `value` to be finite and strictly greater than zero.
pub fn require_positive(value: f32, name: &str) -> Result<f32, StatusCode> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        invalid_arg(&format!("{name} must be finite and greater than zero"))
    }
}

/// Requires `value` to be finite and `>= 0`.
pub fn require_non_negative(value: f32, name: &str) -> Result<f32, StatusCode> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        invalid_arg(&format!("{name} must be finite and non-negative"))
    }
}

/// Requires `value` to be finite and in `[0, 1]`.
pub fn require_unit(value: f32, name: &str) -> Result<f32, StatusCode> {
    if value.is_finite() && (0.0..=1.0).contains(&value) {
        Ok(value)
    } else {
        invalid_arg(&format!("{name} must be finite and in [0, 1]"))
    }
}

/// Requires `value` to be finite and in `[0, 100]`.
pub fn require_percent(value: f32, name: &str) -> Result<f32, StatusCode> {
    if value.is_finite() && (0.0..=100.0).contains(&value) {
        Ok(value)
    } else {
        invalid_arg(&format!("{name} must be finite and in [0, 100]"))
    }
}

/// Requires every component of `value` to be finite.
pub fn require_finite_vec2(value: Vector2, name: &str) -> Result<Vector2, StatusCode> {
    if value.is_finite() {
        Ok(value)
    } else {
        invalid_arg(&format!("{name} must contain only finite values"))
    }
}

/// Requires every component of `value` to be finite.
pub fn require_finite_vec3(value: Vector3, name: &str) -> Result<Vector3, StatusCode> {
    if value.is_finite() {
        Ok(value)
    } else {
        invalid_arg(&format!("{name} must contain only finite values"))
    }
}

/// Requires every component of `value` to be finite and `>= 0`.
pub fn require_non_negative_vec2(value: Vector2, name: &str) -> Result<Vector2, StatusCode> {
    if value.is_finite() && value.to_glam().min_element() >= 0.0 {
        Ok(value)
    } else {
        invalid_arg(&format!("{name} must be finite and non-negative"))
    }
}

/// Requires every component of `value` to be finite and `>= 0`.
pub fn require_non_negative_vec3(value: Vector3, name: &str) -> Result<Vector3, StatusCode> {
    if value.is_finite() && value.to_glam().min_element() >= 0.0 {
        Ok(value)
    } else {
        invalid_arg(&format!("{name} must be finite and non-negative"))
    }
}

/// Validates a wire boolean (`0` or `1`).
pub fn bool_from_u8(value: u8, name: &str) -> Result<bool, StatusCode> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => invalid_arg(&format!("{name} must be 0 or 1")),
    }
}

/// Requires every component of `value` to be finite and strictly greater than zero.
pub fn require_positive_vec2(value: Vector2, name: &str) -> Result<Vector2, StatusCode> {
    let value = require_finite_vec2(value, name)?;
    if value.x > 0.0 && value.y > 0.0 {
        Ok(value)
    } else {
        invalid_arg(&format!("{name} components must be greater than zero"))
    }
}

/// Requires every component of `value` to be finite and strictly greater than zero.
pub fn require_positive_vec3(value: Vector3, name: &str) -> Result<Vector3, StatusCode> {
    let value = require_finite_vec3(value, name)?;
    if value.x > 0.0 && value.y > 0.0 && value.z > 0.0 {
        Ok(value)
    } else {
        invalid_arg(&format!("{name} components must be greater than zero"))
    }
}

/// Requires `value` to be finite and have strictly positive squared length.
pub fn require_non_zero_vec2(value: Vector2, name: &str) -> Result<Vector2, StatusCode> {
    let value = require_finite_vec2(value, name)?;
    let length_squared = value.length_squared();
    if length_squared.is_finite() && length_squared > 0.0 {
        Ok(value)
    } else {
        invalid_arg(&format!("{name} must not be the zero vector"))
    }
}

/// Requires `value` to be finite and have strictly positive squared length.
pub fn require_non_zero_vec3(value: Vector3, name: &str) -> Result<Vector3, StatusCode> {
    let value = require_finite_vec3(value, name)?;
    let length_squared = value.length_squared();
    if length_squared.is_finite() && length_squared > 0.0 {
        Ok(value)
    } else {
        invalid_arg(&format!("{name} must not be the zero vector"))
    }
}

/// Requires `value` to have finite components and strictly positive squared length.
pub fn require_non_zero_quat(value: Quaternion, name: &str) -> Result<Quaternion, StatusCode> {
    if !value.is_finite() {
        return invalid_arg(&format!("{name} must contain only finite values"));
    }
    let length_squared = value.length_squared();
    if length_squared.is_finite() && length_squared > 0.0 {
        Ok(value)
    } else {
        invalid_arg(&format!("{name} must not be the zero quaternion"))
    }
}

#[cfg(test)]
#[path = "../tests/ffi/validation/mod.rs"]
mod tests;
