use std::path::Path;

use acacia_asset::{
    ImporterSettingField, ImporterSettingType, ImporterSettingValue, ImporterSettings,
    ImporterSettingsSchema,
};
pub use acacia_import_support::sprite_settings::{TextureColorSpace, TextureFilter, TextureWrap};
use serde::Deserialize;

use crate::AsepriteError;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AsepriteImportSettings {
    pub pixels_per_unit: f32,
    pub atlas_padding: u32,
    pub filter: TextureFilter,
    pub wrap: TextureWrap,
    pub generate_mips: bool,
    pub premultiply: bool,
    pub color_space: TextureColorSpace,
}

pub fn aseprite_import_settings_schema() -> ImporterSettingsSchema {
    ImporterSettingsSchema::new([
        (
            "pixels_per_unit",
            ImporterSettingField::new(
                ImporterSettingType::Float {
                    minimum: Some(f64::EPSILON),
                    maximum: None,
                },
                ImporterSettingValue::Float(100.0),
            )
            .expect("pixels-per-unit setting must be valid"),
        ),
        (
            "atlas_padding",
            ImporterSettingField::new(
                ImporterSettingType::Integer {
                    minimum: Some(0),
                    maximum: Some(64),
                },
                ImporterSettingValue::Integer(1),
            )
            .expect("atlas-padding setting must be valid"),
        ),
        ("filter", choice("nearest", &["nearest", "linear"])),
        ("wrap", choice("clamp", &["clamp", "repeat", "mirror"])),
        (
            "generate_mips",
            ImporterSettingField::new(
                ImporterSettingType::Boolean,
                ImporterSettingValue::Boolean(true),
            )
            .expect("generate-mips setting must be valid"),
        ),
        (
            "premultiply",
            ImporterSettingField::new(
                ImporterSettingType::Boolean,
                ImporterSettingValue::Boolean(true),
            )
            .expect("premultiply setting must be valid"),
        ),
        ("color_space", choice("srgb", &["srgb", "linear"])),
    ])
    .expect("Aseprite importer settings schema must be valid")
}

fn choice(default: &str, values: &[&str]) -> ImporterSettingField {
    ImporterSettingField::new(
        ImporterSettingType::Choice {
            values: values.iter().map(|value| (*value).to_string()).collect(),
        },
        ImporterSettingValue::String(default.to_string()),
    )
    .expect("Aseprite choice setting must be valid")
}

impl AsepriteImportSettings {
    pub fn decode(settings: &ImporterSettings, source: &Path) -> Result<Self, AsepriteError> {
        aseprite_import_settings_schema()
            .validate(settings)
            .map_err(|error| AsepriteError::Settings {
                path: source.to_path_buf(),
                message: error.to_string(),
            })?;
        let settings: Self =
            acacia_binary::from_value(settings.clone().into()).map_err(|error| {
                AsepriteError::Settings {
                    path: source.to_path_buf(),
                    message: error.to_string(),
                }
            })?;
        settings.validate(source)?;
        Ok(settings)
    }

    fn validate(&self, source: &Path) -> Result<(), AsepriteError> {
        if !self.pixels_per_unit.is_finite() || self.pixels_per_unit <= 0.0 {
            return Err(AsepriteError::Settings {
                path: source.to_path_buf(),
                message: "pixels_per_unit must be finite and greater than zero".to_string(),
            });
        }
        if self.atlas_padding > 64 {
            return Err(AsepriteError::Settings {
                path: source.to_path_buf(),
                message: "atlas_padding must be at most 64".to_string(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/settings/mod.rs"]
mod tests;
