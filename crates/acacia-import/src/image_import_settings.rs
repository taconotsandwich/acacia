use std::collections::BTreeMap;

use acacia_asset::{
    ImporterSettingField, ImporterSettingType, ImporterSettingValue, ImporterSettingsSchema,
};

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
                    ("cell_size".to_string(), nonnegative_integer_array()),
                    (
                        "padding".to_string(),
                        ImporterSettingType::Integer {
                            minimum: Some(0),
                            maximum: None,
                        },
                    ),
                    ("offset".to_string(), nonnegative_integer_array()),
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
                            maximum: None,
                        },
                    ),
                    ("outline".to_string(), polygons()),
                    (
                        "extrude".to_string(),
                        ImporterSettingType::Float {
                            minimum: Some(0.0),
                            maximum: None,
                        },
                    ),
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
                ("extrude", ImporterSettingValue::Float(0.0)),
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
        ("rect".to_string(), nonnegative_integer_array()),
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
                maximum: None,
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
        ("tile_coordinates".to_string(), nonnegative_integer_array()),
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
                maximum: None,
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

fn nonnegative_integer_array() -> ImporterSettingType {
    ImporterSettingType::Array {
        element: Box::new(ImporterSettingType::Integer {
            minimum: Some(0),
            maximum: None,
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
}
