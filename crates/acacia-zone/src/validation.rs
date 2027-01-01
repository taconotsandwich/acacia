use acacia_curve::Curve;

use crate::{ZoneError, ZoneErrorCode};

pub(crate) fn invalid_shape(type_name: &str, field: &str, message: impl Into<String>) -> ZoneError {
    ZoneError::new(ZoneErrorCode::InvalidShape, message).context(type_name, Some(field))
}

pub(crate) fn invalid_transform(type_name: &str, field: &str, message: impl Into<String>) -> ZoneError {
    ZoneError::new(ZoneErrorCode::InvalidTransform, message).context(type_name, Some(field))
}

pub(crate) fn invalid_value(type_name: &str, field: &str, message: impl Into<String>) -> ZoneError {
    ZoneError::new(ZoneErrorCode::InvalidValue, message).context(type_name, Some(field))
}

pub(crate) fn check_positive_scalar(value: f32, type_name: &str, field: &str) -> Result<(), ZoneError> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(invalid_shape(
            type_name,
            field,
            format!("{field} must be finite and greater than zero"),
        ))
    }
}

pub(crate) fn check_non_negative_scalar(value: f32, type_name: &str, field: &str) -> Result<(), ZoneError> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(invalid_shape(
            type_name,
            field,
            format!("{field} must be finite and not negative"),
        ))
    }
}

pub(crate) fn check_blend_distance(type_name: &str, blend_distance: f32) -> Result<(), ZoneError> {
    if blend_distance.is_finite() && blend_distance >= 0.0 {
        Ok(())
    } else {
        Err(invalid_value(
            type_name,
            "blend_distance",
            "blend_distance must be finite and not negative",
        ))
    }
}

pub(crate) fn check_weight(type_name: &str, weight: f32) -> Result<(), ZoneError> {
    if (0.0..=1.0).contains(&weight) {
        Ok(())
    } else {
        Err(invalid_value(
            type_name,
            "weight",
            "weight must be finite and in [0, 1]",
        ))
    }
}

pub(crate) fn check_falloff(type_name: &str, falloff: Option<&Curve<f32>>) -> Result<(), ZoneError> {
    let Some(falloff) = falloff else {
        return Ok(());
    };
    acacia_curve::engine::curve_validate_normalized(falloff).map_err(|error| {
        invalid_value(
            type_name,
            "falloff",
            format!("falloff must be a curve normalized over [0, 1]: {error}"),
        )
    })
}

pub(crate) fn check_zone_falloff(
    type_name: &str,
    blend_distance: f32,
    weight: f32,
    falloff: Option<&Curve<f32>>,
) -> Result<(), ZoneError> {
    check_blend_distance(type_name, blend_distance)?;
    check_weight(type_name, weight)?;
    check_falloff(type_name, falloff)
}
