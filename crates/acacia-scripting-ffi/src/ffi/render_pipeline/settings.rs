use acacia_post::{AntiAliasingMode, ColorGradingMode};
use acacia_render::IndirectDrawConfig;

pub(super) fn setting_u32(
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

pub(super) fn setting_f32(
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

pub(super) fn setting_bool(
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

pub(super) fn setting_string(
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

pub(super) fn color_grading_mode_from_settings(
    settings: &acacia_binary::Table,
) -> Result<ColorGradingMode, String> {
    match setting_u32(settings, "mode", 1)? {
        0 => Ok(ColorGradingMode::Off),
        1 => Ok(ColorGradingMode::Simple),
        2 => Err("setting \"mode\" uses unsupported LUT color grading".to_string()),
        value => Err(format!(
            "setting \"mode\" must be 0 (Off) or 1 (Simple); got unsupported value {value}"
        )),
    }
}

pub(super) fn anti_aliasing_mode_from_settings(
    settings: &acacia_binary::Table,
) -> Result<AntiAliasingMode, String> {
    match setting_u32(settings, "mode", 1)? {
        0 => Ok(AntiAliasingMode::None),
        1 => Ok(AntiAliasingMode::Fxaa),
        2 => Err("setting \"mode\" uses unsupported SMAA".to_string()),
        3 => Err("setting \"mode\" uses unsupported TAA".to_string()),
        value => Err(format!(
            "setting \"mode\" must be 0 (None) or 1 (Fxaa); got unsupported value {value}"
        )),
    }
}

pub(super) fn indirect_draw_config_from_settings(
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

pub(super) fn setting_u32_at_least(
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

pub(super) fn setting_u32_in_range(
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

pub(super) fn setting_positive_f32(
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

pub(super) fn setting_non_negative_f32(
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

pub(super) fn setting_f32_in_range(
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
