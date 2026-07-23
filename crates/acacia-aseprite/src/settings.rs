use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    ImporterSettingField, ImporterSettingType, ImporterSettingValue, ImporterSettingsSchema,
};
use serde::{Deserialize, Serialize};

use crate::AsepriteError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureFilter {
    Nearest,
    Linear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureWrap {
    Clamp,
    Repeat,
    Mirror,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AsepriteImportSettings {
    pub pixels_per_unit: f32,
    pub atlas_padding: u32,
    pub filter: TextureFilter,
    pub wrap: TextureWrap,
}

impl Default for AsepriteImportSettings {
    fn default() -> Self {
        Self {
            pixels_per_unit: 100.0,
            atlas_padding: 1,
            filter: TextureFilter::Nearest,
            wrap: TextureWrap::Clamp,
        }
    }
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
    pub fn load(source: &Path) -> Result<Self, AsepriteError> {
        let path = aseprite_sidecar_path(source).ok_or_else(|| AsepriteError::Settings {
            path: source.to_path_buf(),
            message: "source has no file name".to_string(),
        })?;
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(source) => {
                return Err(AsepriteError::Io {
                    path: path.clone(),
                    source,
                });
            }
        };
        let settings: Self = toml::from_str(&text).map_err(|error| AsepriteError::Settings {
            path: path.clone(),
            message: error.to_string(),
        })?;
        settings.validate(&path)?;
        Ok(settings)
    }

    pub fn validate(&self, path: &Path) -> Result<(), AsepriteError> {
        if !self.pixels_per_unit.is_finite() || self.pixels_per_unit <= 0.0 {
            return Err(AsepriteError::Settings {
                path: path.to_path_buf(),
                message: "pixels_per_unit must be finite and greater than zero".to_string(),
            });
        }
        if self.atlas_padding > 64 {
            return Err(AsepriteError::Settings {
                path: path.to_path_buf(),
                message: "atlas_padding must be at most 64".to_string(),
            });
        }
        Ok(())
    }
}

pub fn aseprite_sidecar_path(source: &Path) -> Option<PathBuf> {
    let file_name = source.file_name()?.to_str()?;
    Some(source.with_file_name(format!("{file_name}.asepriteimport")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_name_is_exactly_appended() {
        let path = aseprite_sidecar_path(Path::new("assets/hero.aseprite")).unwrap();
        assert_eq!(path, Path::new("assets/hero.aseprite.asepriteimport"));
    }

    #[test]
    fn unknown_settings_are_rejected() {
        let error = toml::from_str::<AsepriteImportSettings>(
            "pixels_per_unit=100\natlas_padding=1\nfilter='nearest'\nwrap='clamp'\nunknown=true",
        )
        .unwrap_err();
        assert!(error.to_string().contains("unknown field"));
    }

    #[test]
    fn catalog_defaults_match_the_importer_defaults() {
        let schema = aseprite_import_settings_schema();
        let defaults = schema.defaults();

        schema.validate(&defaults).unwrap();
        assert_eq!(
            defaults.get("pixels_per_unit"),
            Some(&ImporterSettingValue::Float(100.0))
        );
        assert_eq!(
            defaults.get("atlas_padding"),
            Some(&ImporterSettingValue::Integer(1))
        );
        assert_eq!(
            defaults.get("filter"),
            Some(&ImporterSettingValue::String("nearest".to_string()))
        );
        assert_eq!(
            defaults.get("wrap"),
            Some(&ImporterSettingValue::String("clamp".to_string()))
        );
    }
}
