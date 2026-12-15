//! Generic feature-settings readers shared by the authored-renderer apply path.
//!
//! These pull typed values (with defaults and range checks) out of a feature's
//! authored settings [`acacia_binary::Table`]. They are the common vocabulary the
//! per-package feature constructors use to interpret their settings, kept here in
//! `acacia-render` so every render package reads authored settings the same way.
//! Feature-kind-specific parsers (shadow cubemaps, skybox faces, tonemap curves)
//! stay with the packages that own those features.

/// Error reading or validating an authored feature setting.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum RenderSettingError {
    #[error("setting \"{key}\" must be an unsigned integer")]
    ExpectedUnsignedInt { key: String },
    #[error("setting \"{key}\" is outside the u32 range")]
    U32OutOfRange { key: String },
    #[error("setting \"{key}\" must be a number")]
    ExpectedNumber { key: String },
    #[error("setting \"{key}\" must be a boolean")]
    ExpectedBool { key: String },
    #[error("setting \"{key}\" must be a string")]
    ExpectedString { key: String },
    #[error("setting \"{key}\" must be at least {min}")]
    U32BelowMin { key: String, min: u32 },
    #[error("setting \"{key}\" must be between {min} and {max}")]
    U32OutOfBounds { key: String, min: u32, max: u32 },
    #[error("setting \"{key}\" must be greater than zero")]
    ExpectedPositive { key: String },
    #[error("setting \"{key}\" must be non-negative")]
    ExpectedNonNegative { key: String },
    #[error("setting \"{key}\" must be between {min} and {max}")]
    F32OutOfBounds { key: String, min: f32, max: f32 },
}

/// Read a `u32` setting, falling back to `default` when the key is absent.
pub fn setting_u32(settings: &acacia_binary::Table, key: &str, default: u32) -> Result<u32, RenderSettingError> {
    let Some(value) = settings.get(key) else {
        return Ok(default);
    };

    let Some(value) = value.as_integer() else {
        return Err(RenderSettingError::ExpectedUnsignedInt { key: key.to_owned() });
    };
    if !(0..=i64::from(u32::MAX)).contains(&value) {
        return Err(RenderSettingError::U32OutOfRange { key: key.to_owned() });
    }
    Ok(value as u32)
}

/// Read an `f32` setting, accepting an integer or float, falling back to
/// `default` when the key is absent.
pub fn setting_f32(settings: &acacia_binary::Table, key: &str, default: f32) -> Result<f32, RenderSettingError> {
    let Some(value) = settings.get(key) else {
        return Ok(default);
    };

    if let Some(value) = value.as_float() {
        return Ok(value as f32);
    }
    if let Some(value) = value.as_integer() {
        return Ok(value as f32);
    }
    Err(RenderSettingError::ExpectedNumber { key: key.to_owned() })
}

/// Read a `bool` setting, falling back to `default` when the key is absent.
pub fn setting_bool(settings: &acacia_binary::Table, key: &str, default: bool) -> Result<bool, RenderSettingError> {
    let Some(value) = settings.get(key) else {
        return Ok(default);
    };

    value
        .as_bool()
        .ok_or_else(|| RenderSettingError::ExpectedBool { key: key.to_owned() })
}

/// Read an optional string setting; an absent key or an empty string yields
/// `None`.
pub fn setting_string(settings: &acacia_binary::Table, key: &str) -> Result<Option<String>, RenderSettingError> {
    let Some(value) = settings.get(key) else {
        return Ok(None);
    };

    let Some(value) = value.as_str() else {
        return Err(RenderSettingError::ExpectedString { key: key.to_owned() });
    };
    if value.is_empty() {
        return Ok(None);
    }
    Ok(Some(value.to_string()))
}

/// Read a `u32` setting and require it to be at least `min`.
pub fn setting_u32_at_least(
    settings: &acacia_binary::Table,
    key: &str,
    default: u32,
    min: u32,
) -> Result<u32, RenderSettingError> {
    let value = setting_u32(settings, key, default)?;
    if value < min {
        return Err(RenderSettingError::U32BelowMin {
            key: key.to_owned(),
            min,
        });
    }
    Ok(value)
}

/// Read a `u32` setting and require it to fall within `min..=max`.
pub fn setting_u32_in_range(
    settings: &acacia_binary::Table,
    key: &str,
    default: u32,
    min: u32,
    max: u32,
) -> Result<u32, RenderSettingError> {
    let value = setting_u32(settings, key, default)?;
    if value < min || value > max {
        return Err(RenderSettingError::U32OutOfBounds {
            key: key.to_owned(),
            min,
            max,
        });
    }
    Ok(value)
}

/// Read an `f32` setting and require it to be strictly greater than zero.
pub fn setting_positive_f32(
    settings: &acacia_binary::Table,
    key: &str,
    default: f32,
) -> Result<f32, RenderSettingError> {
    let value = setting_f32(settings, key, default)?;
    if value <= 0.0 {
        return Err(RenderSettingError::ExpectedPositive { key: key.to_owned() });
    }
    Ok(value)
}

/// Read an `f32` setting and require it to be non-negative.
pub fn setting_non_negative_f32(
    settings: &acacia_binary::Table,
    key: &str,
    default: f32,
) -> Result<f32, RenderSettingError> {
    let value = setting_f32(settings, key, default)?;
    if value < 0.0 {
        return Err(RenderSettingError::ExpectedNonNegative { key: key.to_owned() });
    }
    Ok(value)
}

/// Read an `f32` setting and require it to fall within `min..=max`.
pub fn setting_f32_in_range(
    settings: &acacia_binary::Table,
    key: &str,
    default: f32,
    min: f32,
    max: f32,
) -> Result<f32, RenderSettingError> {
    let value = setting_f32(settings, key, default)?;
    if value < min || value > max {
        return Err(RenderSettingError::F32OutOfBounds {
            key: key.to_owned(),
            min,
            max,
        });
    }
    Ok(value)
}

#[cfg(test)]
#[path = "../tests/config/settings/mod.rs"]
mod tests;
