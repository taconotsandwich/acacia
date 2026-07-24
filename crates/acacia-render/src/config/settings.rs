//! Generic feature-settings readers shared by the authored-renderer apply path.
//!
//! These pull typed values (with defaults and range checks) out of a feature's
//! authored settings [`acacia_binary::Table`]. They are the common vocabulary the
//! per-package feature constructors use to interpret their settings, kept here in
//! `acacia-render` so every render package reads authored settings the same way.
//! Feature-kind-specific parsers (shadow cubemaps, skybox faces, tonemap curves)
//! stay with the packages that own those features.

#[cfg(feature = "render3d")]
use crate::IndirectDrawConfig;

/// Read a `u32` setting, falling back to `default` when the key is absent.
pub fn setting_u32(
    settings: &acacia_binary::Table,
    key: &str,
    default: u32,
) -> Result<u32, String> {
    let Some(value) = settings.get(key) else {
        return Ok(default);
    };

    let Some(value) = value.as_integer() else {
        return Err(format!("setting \"{key}\" must be an unsigned integer"));
    };
    if !(0..=i64::from(u32::MAX)).contains(&value) {
        return Err(format!("setting \"{key}\" is outside the u32 range"));
    }
    Ok(value as u32)
}

/// Read an `f32` setting, accepting an integer or float, falling back to
/// `default` when the key is absent.
pub fn setting_f32(
    settings: &acacia_binary::Table,
    key: &str,
    default: f32,
) -> Result<f32, String> {
    let Some(value) = settings.get(key) else {
        return Ok(default);
    };

    if let Some(value) = value.as_float() {
        return Ok(value as f32);
    }
    if let Some(value) = value.as_integer() {
        return Ok(value as f32);
    }
    Err(format!("setting \"{key}\" must be a number"))
}

/// Read a `bool` setting, falling back to `default` when the key is absent.
pub fn setting_bool(
    settings: &acacia_binary::Table,
    key: &str,
    default: bool,
) -> Result<bool, String> {
    let Some(value) = settings.get(key) else {
        return Ok(default);
    };

    value
        .as_bool()
        .ok_or_else(|| format!("setting \"{key}\" must be a boolean"))
}

/// Read an optional string setting; an absent key or an empty string yields
/// `None`.
pub fn setting_string(
    settings: &acacia_binary::Table,
    key: &str,
) -> Result<Option<String>, String> {
    let Some(value) = settings.get(key) else {
        return Ok(None);
    };

    let Some(value) = value.as_str() else {
        return Err(format!("setting \"{key}\" must be a string"));
    };
    if value.is_empty() {
        return Ok(None);
    }
    Ok(Some(value.to_string()))
}

/// Build an [`IndirectDrawConfig`] from a feature's authored settings.
#[cfg(feature = "render3d")]
pub fn indirect_draw_config_from_settings(
    settings: &acacia_binary::Table,
) -> Result<IndirectDrawConfig, String> {
    Ok(IndirectDrawConfig {
        max_draws: setting_u32_at_least(
            settings,
            "max_draws",
            IndirectDrawConfig::default().max_draws,
            1,
        )?,
        compact_draws: setting_bool(
            settings,
            "compact_draws",
            IndirectDrawConfig::default().compact_draws,
        )?,
    })
}

/// Read a `u32` setting and require it to be at least `min`.
pub fn setting_u32_at_least(
    settings: &acacia_binary::Table,
    key: &str,
    default: u32,
    min: u32,
) -> Result<u32, String> {
    let value = setting_u32(settings, key, default)?;
    if value < min {
        return Err(format!("setting \"{key}\" must be at least {min}"));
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
) -> Result<u32, String> {
    let value = setting_u32(settings, key, default)?;
    if value < min || value > max {
        return Err(format!("setting \"{key}\" must be between {min} and {max}"));
    }
    Ok(value)
}

/// Read an `f32` setting and require it to be strictly greater than zero.
pub fn setting_positive_f32(
    settings: &acacia_binary::Table,
    key: &str,
    default: f32,
) -> Result<f32, String> {
    let value = setting_f32(settings, key, default)?;
    if value <= 0.0 {
        return Err(format!("setting \"{key}\" must be greater than zero"));
    }
    Ok(value)
}

/// Read an `f32` setting and require it to be non-negative.
pub fn setting_non_negative_f32(
    settings: &acacia_binary::Table,
    key: &str,
    default: f32,
) -> Result<f32, String> {
    let value = setting_f32(settings, key, default)?;
    if value < 0.0 {
        return Err(format!("setting \"{key}\" must be non-negative"));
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
) -> Result<f32, String> {
    let value = setting_f32(settings, key, default)?;
    if value < min || value > max {
        return Err(format!("setting \"{key}\" must be between {min} and {max}"));
    }
    Ok(value)
}
