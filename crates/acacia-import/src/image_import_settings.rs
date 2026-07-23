use std::collections::BTreeMap;

use acacia_asset::{
    AssetRegistryError, ImporterSettingField, ImporterSettingType, ImporterSettingValue,
    ImporterSettings, ImporterSettingsSchema,
};
use acacia_import_support::sprite_settings::{
    SpriteMode, SpriteSettings, TextureColorSpace, TextureSettings,
};
use acacia_import_support::terrain_settings::validate_terrain_image_settings;
pub(crate) use acacia_import_support::terrain_settings::{
    TerrainImageFormat as TerrainHeightmapFormat,
    TerrainImageImportSettings as TerrainImageSettings, MAX_GRID_AXIS, MAX_RESOLUTION,
};
use serde::Deserialize;

const MAX_SPRITE_DIMENSION: u32 = 16_384;
const MAX_POLYGON_VERTICES: u32 = u16::MAX as u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ImageAssetKind {
    Texture,
    Sprite,
    Terrain,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ImageImportSettings {
    pub asset_kind: ImageAssetKind,
    pub texture: TextureSettings,
    pub sprite: SpriteSettings,
    pub terrain: TerrainImageSettings,
}

pub(crate) fn decode_image_import_settings(
    settings: &ImporterSettings,
) -> Result<ImageImportSettings, AssetRegistryError> {
    image_import_settings_schema()
        .validate(settings)
        .map_err(|error| {
            AssetRegistryError::Import(format!("invalid image importer settings: {error}"))
        })?;
    let decoded: ImageImportSettings =
        acacia_binary::from_value(settings.clone().into()).map_err(|error| {
            AssetRegistryError::Import(format!("invalid image importer settings: {error}"))
        })?;
    validate_runtime_settings(&decoded)?;
    Ok(decoded)
}

fn validate_runtime_settings(settings: &ImageImportSettings) -> Result<(), AssetRegistryError> {
    if !settings.sprite.pixels_per_unit.is_finite() || settings.sprite.pixels_per_unit <= 0.0 {
        return Err(settings_error(
            "sprite.pixels_per_unit must be finite and greater than zero",
        ));
    }
    if settings
        .sprite
        .pivot
        .iter()
        .chain(settings.sprite.border.iter())
        .any(|value| !value.is_finite())
    {
        return Err(settings_error("sprite pivot and border must be finite"));
    }
    if settings
        .sprite
        .polygon
        .outline
        .iter()
        .flatten()
        .flatten()
        .any(|value| !value.is_finite())
    {
        return Err(settings_error(
            "sprite.polygon.outline coordinates must be finite",
        ));
    }
    if settings.texture.normal_map
        && !matches!(settings.texture.color_space, TextureColorSpace::Linear)
    {
        return Err(settings_error(
            "texture.normal_map requires texture.color_space 'linear'",
        ));
    }
    if matches!(settings.sprite.mode, SpriteMode::Grid)
        && settings.sprite.grid.cell_size.contains(&0)
    {
        return Err(settings_error(
            "sprite.grid.cell_size must contain positive dimensions",
        ));
    }
    if settings
        .sprite
        .grid
        .cell_size
        .iter()
        .chain(settings.sprite.grid.offset.iter())
        .any(|value| *value > MAX_SPRITE_DIMENSION)
        || settings.sprite.grid.padding > MAX_SPRITE_DIMENSION
    {
        return Err(settings_error("sprite grid integers must not exceed 16384"));
    }
    if !(3..=MAX_POLYGON_VERTICES).contains(&settings.sprite.polygon.sides) {
        return Err(settings_error("sprite.polygon.sides must be in 3..=65535"));
    }
    if matches!(settings.sprite.mode, SpriteMode::Manual) {
        if settings.sprite.frames.is_empty() {
            return Err(settings_error(
                "sprite.frames must contain at least one manual frame",
            ));
        }
        for frame in &settings.sprite.frames {
            if frame.id.is_empty() || frame.name.is_empty() {
                return Err(settings_error(
                    "manual frame id and name must both be non-empty",
                ));
            }
            if frame.rect[2] == 0 || frame.rect[3] == 0 {
                return Err(settings_error(
                    "manual frame rect width and height must be positive",
                ));
            }
            let end_x = frame.rect[0]
                .checked_add(frame.rect[2])
                .ok_or_else(|| settings_error("manual frame rect x endpoint overflows"))?;
            let end_y = frame.rect[1]
                .checked_add(frame.rect[3])
                .ok_or_else(|| settings_error("manual frame rect y endpoint overflows"))?;
            if end_x > MAX_SPRITE_DIMENSION || end_y > MAX_SPRITE_DIMENSION {
                return Err(settings_error(
                    "manual frame rect endpoints must not exceed 16384",
                ));
            }
            if frame
                .pivot
                .iter()
                .chain(frame.border.iter())
                .chain(frame.outline.iter().flatten().flatten())
                .chain(frame.physics.iter().flatten().flatten())
                .any(|value| !value.is_finite())
            {
                return Err(settings_error(
                    "manual frame pivot, border, outline, and physics values must be finite",
                ));
            }
        }
    }
    validate_terrain_image_settings(&settings.terrain)
        .map_err(|error| settings_error(&format!("terrain: {error}")))?;
    Ok(())
}

fn settings_error(message: &str) -> AssetRegistryError {
    AssetRegistryError::Import(format!("invalid image importer settings: {message}"))
}

pub(crate) fn image_import_settings_schema() -> ImporterSettingsSchema {
    ImporterSettingsSchema::new([
        (
            "asset_kind",
            choice("texture", &["texture", "sprite", "terrain"]),
        ),
        (
            "texture",
            field(
                ImporterSettingType::Object {
                    fields: texture_fields(),
                },
                table([
                    ("filter", string("nearest")),
                    ("wrap", string("clamp")),
                    ("generate_mips", ImporterSettingValue::Boolean(true)),
                    ("max_size", ImporterSettingValue::Integer(4_096)),
                    ("compression", string("auto")),
                    ("color_space", string("srgb")),
                    ("premultiply", ImporterSettingValue::Boolean(true)),
                    ("normal_map", ImporterSettingValue::Boolean(false)),
                    ("sibling_normal", string("")),
                ]),
            ),
        ),
        (
            "sprite",
            field(
                ImporterSettingType::Object {
                    fields: sprite_fields(),
                },
                sprite_defaults(),
            ),
        ),
        (
            "terrain",
            field(
                ImporterSettingType::Object {
                    fields: terrain_fields(),
                },
                table([
                    ("resolution", ImporterSettingValue::Integer(513)),
                    ("tile_world_size", ImporterSettingValue::Float(256.0)),
                    ("height_range", floats(&[0.0, 1.0])),
                    ("format", string("r16unorm")),
                    ("r32_height_range", floats(&[0.0, 1.0])),
                    ("tile_coordinates", integers(&[0, 0])),
                    ("splatmaps", strings(&[])),
                    ("holes", string("")),
                    ("hole_threshold", ImporterSettingValue::Integer(127)),
                    ("detail_density", string("")),
                    ("split", ImporterSettingValue::Integer(1)),
                ]),
            ),
        ),
    ])
    .expect("image importer settings schema must be valid")
}

fn texture_fields() -> BTreeMap<String, ImporterSettingType> {
    BTreeMap::from([
        ("filter".to_string(), choice_type(&["nearest", "linear"])),
        (
            "wrap".to_string(),
            choice_type(&["clamp", "repeat", "mirror"]),
        ),
        ("generate_mips".to_string(), ImporterSettingType::Boolean),
        (
            "max_size".to_string(),
            ImporterSettingType::Integer {
                minimum: Some(1),
                maximum: Some(16_384),
            },
        ),
        (
            "compression".to_string(),
            choice_type(&["auto", "none", "bc7", "astc4x4", "etc2"]),
        ),
        ("color_space".to_string(), choice_type(&["srgb", "linear"])),
        ("premultiply".to_string(), ImporterSettingType::Boolean),
        ("normal_map".to_string(), ImporterSettingType::Boolean),
        ("sibling_normal".to_string(), ImporterSettingType::String),
    ])
}

fn sprite_fields() -> BTreeMap<String, ImporterSettingType> {
    BTreeMap::from([
        (
            "pixels_per_unit".to_string(),
            ImporterSettingType::Float {
                minimum: Some(f64::EPSILON),
                maximum: None,
            },
        ),
        ("pivot".to_string(), float_array()),
        ("border".to_string(), float_array()),
        (
            "mode".to_string(),
            choice_type(&["single", "grid", "manual", "polygon", "automatic"]),
        ),
        (
            "grid".to_string(),
            ImporterSettingType::Object {
                fields: BTreeMap::from([
                    ("cell_size".to_string(), sprite_dimension_array(1)),
                    (
                        "padding".to_string(),
                        ImporterSettingType::Integer {
                            minimum: Some(0),
                            maximum: Some(i64::from(MAX_SPRITE_DIMENSION)),
                        },
                    ),
                    ("offset".to_string(), sprite_dimension_array(0)),
                    ("name_prefix".to_string(), ImporterSettingType::String),
                ]),
            },
        ),
        (
            "polygon".to_string(),
            ImporterSettingType::Object {
                fields: BTreeMap::from([
                    (
                        "sides".to_string(),
                        ImporterSettingType::Integer {
                            minimum: Some(3),
                            maximum: Some(i64::from(MAX_POLYGON_VERTICES)),
                        },
                    ),
                    ("outline".to_string(), polygons()),
                ]),
            },
        ),
        (
            "automatic".to_string(),
            ImporterSettingType::Object {
                fields: BTreeMap::from([
                    (
                        "min_alpha".to_string(),
                        ImporterSettingType::Integer {
                            minimum: Some(0),
                            maximum: Some(255),
                        },
                    ),
                    ("trim".to_string(), ImporterSettingType::Boolean),
                ]),
            },
        ),
        (
            "frames".to_string(),
            ImporterSettingType::Array {
                element: Box::new(ImporterSettingType::Object {
                    fields: frame_fields(),
                }),
            },
        ),
    ])
}

fn sprite_defaults() -> ImporterSettingValue {
    table([
        ("pixels_per_unit", ImporterSettingValue::Float(100.0)),
        ("pivot", floats(&[0.5, 0.5])),
        ("border", floats(&[0.0, 0.0, 0.0, 0.0])),
        ("mode", string("single")),
        (
            "grid",
            table([
                ("cell_size", integers(&[1, 1])),
                ("padding", ImporterSettingValue::Integer(0)),
                ("offset", integers(&[0, 0])),
                ("name_prefix", string("sprite")),
            ]),
        ),
        (
            "polygon",
            table([
                ("sides", ImporterSettingValue::Integer(8)),
                ("outline", ImporterSettingValue::Array(Vec::new())),
            ]),
        ),
        (
            "automatic",
            table([
                ("min_alpha", ImporterSettingValue::Integer(1)),
                ("trim", ImporterSettingValue::Boolean(true)),
            ]),
        ),
        ("frames", ImporterSettingValue::Array(Vec::new())),
    ])
}

fn frame_fields() -> BTreeMap<String, ImporterSettingType> {
    BTreeMap::from([
        ("id".to_string(), ImporterSettingType::String),
        ("name".to_string(), ImporterSettingType::String),
        ("rect".to_string(), sprite_dimension_array(0)),
        ("pivot".to_string(), float_array()),
        ("border".to_string(), float_array()),
        ("outline".to_string(), polygons()),
        ("physics".to_string(), polygons()),
    ])
}

fn terrain_fields() -> BTreeMap<String, ImporterSettingType> {
    BTreeMap::from([
        (
            "resolution".to_string(),
            ImporterSettingType::Integer {
                minimum: Some(2),
                maximum: Some(i64::from(MAX_RESOLUTION)),
            },
        ),
        (
            "tile_world_size".to_string(),
            ImporterSettingType::Float {
                minimum: Some(f64::EPSILON),
                maximum: None,
            },
        ),
        ("height_range".to_string(), float_array()),
        (
            "format".to_string(),
            choice_type(&["r16unorm", "r32_float"]),
        ),
        ("r32_height_range".to_string(), float_array()),
        (
            "tile_coordinates".to_string(),
            bounded_integer_array(0, i64::from(MAX_GRID_AXIS - 1)),
        ),
        ("splatmaps".to_string(), string_array()),
        ("holes".to_string(), ImporterSettingType::String),
        (
            "hole_threshold".to_string(),
            ImporterSettingType::Integer {
                minimum: Some(0),
                maximum: Some(255),
            },
        ),
        ("detail_density".to_string(), ImporterSettingType::String),
        (
            "split".to_string(),
            ImporterSettingType::Integer {
                minimum: Some(1),
                maximum: Some(i64::from(MAX_GRID_AXIS)),
            },
        ),
    ])
}

fn field(setting_type: ImporterSettingType, default: ImporterSettingValue) -> ImporterSettingField {
    ImporterSettingField::new(setting_type, default)
        .expect("built-in image importer setting must be valid")
}

fn choice(default: &str, values: &[&str]) -> ImporterSettingField {
    field(choice_type(values), string(default))
}

fn choice_type(values: &[&str]) -> ImporterSettingType {
    ImporterSettingType::Choice {
        values: values.iter().map(|value| (*value).to_string()).collect(),
    }
}

fn float_array() -> ImporterSettingType {
    ImporterSettingType::Array {
        element: Box::new(ImporterSettingType::Float {
            minimum: None,
            maximum: None,
        }),
    }
}

fn bounded_integer_array(minimum: i64, maximum: i64) -> ImporterSettingType {
    ImporterSettingType::Array {
        element: Box::new(ImporterSettingType::Integer {
            minimum: Some(minimum),
            maximum: Some(maximum),
        }),
    }
}

fn sprite_dimension_array(minimum: i64) -> ImporterSettingType {
    ImporterSettingType::Array {
        element: Box::new(ImporterSettingType::Integer {
            minimum: Some(minimum),
            maximum: Some(i64::from(MAX_SPRITE_DIMENSION)),
        }),
    }
}

fn string_array() -> ImporterSettingType {
    ImporterSettingType::Array {
        element: Box::new(ImporterSettingType::String),
    }
}

fn polygons() -> ImporterSettingType {
    ImporterSettingType::Array {
        element: Box::new(ImporterSettingType::Array {
            element: Box::new(float_array()),
        }),
    }
}

fn string(value: &str) -> ImporterSettingValue {
    ImporterSettingValue::String(value.to_string())
}

fn strings(values: &[&str]) -> ImporterSettingValue {
    ImporterSettingValue::Array(values.iter().map(|value| string(value)).collect())
}

fn floats(values: &[f64]) -> ImporterSettingValue {
    ImporterSettingValue::Array(
        values
            .iter()
            .copied()
            .map(ImporterSettingValue::Float)
            .collect(),
    )
}

fn integers(values: &[i64]) -> ImporterSettingValue {
    ImporterSettingValue::Array(
        values
            .iter()
            .copied()
            .map(ImporterSettingValue::Integer)
            .collect(),
    )
}

fn table<const N: usize>(entries: [(&str, ImporterSettingValue); N]) -> ImporterSettingValue {
    ImporterSettingValue::Table(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_defaults_select_plain_texture_and_cover_every_kind() {
        let schema = image_import_settings_schema();
        let defaults = schema.defaults();

        schema.validate(&defaults).unwrap();
        assert_eq!(defaults.get("asset_kind"), Some(&string("texture")));
        assert!(matches!(
            defaults.get("texture"),
            Some(ImporterSettingValue::Table(texture))
                if texture.get("compression") == Some(&string("auto"))
        ));
        assert!(matches!(
            defaults.get("sprite"),
            Some(ImporterSettingValue::Table(sprite))
                if sprite.get("mode") == Some(&string("single"))
        ));
        assert!(matches!(
            defaults.get("terrain"),
            Some(ImporterSettingValue::Table(terrain))
                if terrain.get("resolution") == Some(&ImporterSettingValue::Integer(513))
        ));
    }

    #[test]
    fn sprite_integer_boundaries_decode_as_complete_settings() {
        let defaults = image_import_settings_schema().defaults();
        let mut root = defaults.values().clone();
        let sprite = root
            .get_mut("sprite")
            .and_then(ImporterSettingValue::as_table_mut)
            .expect("sprite settings table");
        sprite.insert("mode".to_string(), string("manual"));
        let grid = sprite
            .get_mut("grid")
            .and_then(ImporterSettingValue::as_table_mut)
            .expect("grid settings table");
        grid.insert(
            "cell_size".to_string(),
            integers(&[i64::from(MAX_SPRITE_DIMENSION), 1]),
        );
        grid.insert(
            "padding".to_string(),
            ImporterSettingValue::Integer(i64::from(MAX_SPRITE_DIMENSION)),
        );
        grid.insert(
            "offset".to_string(),
            integers(&[
                i64::from(MAX_SPRITE_DIMENSION),
                i64::from(MAX_SPRITE_DIMENSION),
            ]),
        );
        let polygon = sprite
            .get_mut("polygon")
            .and_then(ImporterSettingValue::as_table_mut)
            .expect("polygon settings table");
        polygon.insert(
            "sides".to_string(),
            ImporterSettingValue::Integer(i64::from(MAX_POLYGON_VERTICES)),
        );
        sprite.insert(
            "frames".to_string(),
            ImporterSettingValue::Array(vec![table([
                ("id", string("edge")),
                ("name", string("edge")),
                (
                    "rect",
                    integers(&[
                        i64::from(MAX_SPRITE_DIMENSION - 1),
                        i64::from(MAX_SPRITE_DIMENSION - 1),
                        1,
                        1,
                    ]),
                ),
                ("pivot", floats(&[0.5, 0.5])),
                ("border", floats(&[0.0, 0.0, 0.0, 0.0])),
                ("outline", ImporterSettingValue::Array(Vec::new())),
                ("physics", ImporterSettingValue::Array(Vec::new())),
            ])]),
        );

        let decoded =
            decode_image_import_settings(&ImporterSettings::new(root).expect("boundary settings"))
                .expect("decode boundary settings");

        assert_eq!(
            decoded.sprite.frames[0].rect,
            [MAX_SPRITE_DIMENSION - 1, MAX_SPRITE_DIMENSION - 1, 1, 1]
        );
        assert_eq!(decoded.sprite.polygon.sides, MAX_POLYGON_VERTICES);
    }
}
