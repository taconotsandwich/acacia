use std::collections::BTreeMap;

use acacia_asset::{
    ImporterSettingField, ImporterSettingType, ImporterSettingValue, ImporterSettingsSchema,
};

use crate::ModelImportCapabilities;

pub fn model_import_settings_schema(
    capabilities: ModelImportCapabilities,
) -> ImporterSettingsSchema {
    ImporterSettingsSchema::new([
        ("generate_node", boolean(true)),
        ("import_materials", boolean(true)),
        ("import_animations", boolean(capabilities.animation())),
        ("import_skinning", boolean(capabilities.animation())),
        ("import_morphs", boolean(capabilities.animation())),
        (
            "animation_sample_rate",
            float(30.0, Some(1.0), Some(1_000.0)),
        ),
        ("animation_loop", boolean(false)),
        #[cfg(feature = "animation")]
        (
            "animation_compression",
            crate::compression_settings::schema(),
        ),
        ("scale", float(1.0, Some(f64::EPSILON), None)),
        #[cfg(feature = "animation")]
        (
            "animation_streaming",
            crate::compression_settings::streaming_schema(),
        ),
        ("flip_uv_v", boolean(false)),
        ("generate_lightmap_uvs", optional(boolean(false))),
        ("lightmap_uv_padding", optional(integer(4, 0, 2047))),
        ("lightmap_uv_resolution", optional(integer(1024, 16, 4096))),
        (
            "material_pipeline",
            choice("pbr", &["pbr", "unlit", "stylized"]),
        ),
        (
            "cubic_spline",
            choice(
                "resample",
                if capabilities.cubic_spline() {
                    &["resample", "keyframes"]
                } else {
                    &["resample"]
                },
            ),
        ),
        (
            "texture_color_space",
            choice("auto", &["auto", "srgb", "linear"]),
        ),
        (
            "textures",
            field(
                ImporterSettingType::Map {
                    value: Box::new(ImporterSettingType::String),
                },
                table([]),
            ),
        ),
        (
            "materials",
            field(
                ImporterSettingType::Map {
                    value: Box::new(ImporterSettingType::Object {
                        fields: material_fields(),
                    }),
                },
                table([]),
            ),
        ),
        (
            "morph_bindings",
            field(
                ImporterSettingType::Optional {
                    value: Box::new(ImporterSettingType::Map {
                        value: Box::new(ImporterSettingType::String),
                    }),
                    default: table([]),
                },
                table([]),
            ),
        ),
        (
            "lod",
            field(
                ImporterSettingType::Object {
                    fields: lod_fields(),
                },
                table([
                    ("enabled", ImporterSettingValue::Boolean(capabilities.lod())),
                    ("target_ratios", floats(&[0.5, 0.25])),
                    ("target_error", ImporterSettingValue::Float(0.02)),
                    ("screen_thresholds", floats(&[0.4, 0.15])),
                ]),
            ),
        ),
    ])
    .expect("model importer settings schema must be valid")
}

fn material_fields() -> BTreeMap<String, ImporterSettingType> {
    let mut fields = BTreeMap::new();
    fields.insert("base_color".to_string(), unit_float_array());
    fields.insert("alpha_mode".to_string(), ImporterSettingType::String);
    fields.insert("metallic".to_string(), unit_float());
    fields.insert(
        "roughness".to_string(),
        bounded_float(Some(0.04), Some(1.0)),
    );
    fields.insert("emissive_color".to_string(), nonnegative_float_array());
    fields.insert("emissive_strength".to_string(), nonnegative_float());
    fields.insert("tiling".to_string(), float_array());
    fields.insert("offset".to_string(), float_array());
    for name in [
        "albedo_texture",
        "normal_texture",
        "shade_texture",
        "shade_mask_texture",
        "matcap_texture",
        "matcap_mask_texture",
        "rim_mask_texture",
        "outline_mask_texture",
        "metallic_roughness_texture",
        "occlusion_texture",
        "emissive_texture",
        "alpha_texture",
    ] {
        fields.insert(
            name.to_string(),
            ImporterSettingType::Optional {
                value: Box::new(ImporterSettingType::String),
                default: ImporterSettingValue::String(String::new()),
            },
        );
    }
    fields.insert("shade_color".to_string(), nonnegative_float_array());
    fields.insert("rim_color".to_string(), nonnegative_float_array());
    fields.insert("outline_color".to_string(), nonnegative_float_array());
    for name in [
        "shadow_strength",
        "matcap_strength",
        "rim_strength",
        "outline_width",
    ] {
        fields.insert(name.to_string(), nonnegative_float());
    }
    fields.insert("shadow_threshold".to_string(), unit_float());
    fields.insert(
        "shadow_softness".to_string(),
        bounded_float(Some(0.001), Some(1.0)),
    );
    fields.insert("rim_width".to_string(), bounded_float(Some(0.001), None));
    fields.insert("double_sided".to_string(), ImporterSettingType::Boolean);
    fields
}

fn lod_fields() -> BTreeMap<String, ImporterSettingType> {
    BTreeMap::from([
        ("enabled".to_string(), ImporterSettingType::Boolean),
        ("target_ratios".to_string(), unit_float_array()),
        (
            "target_error".to_string(),
            bounded_float(Some(f64::EPSILON), None),
        ),
        ("screen_thresholds".to_string(), unit_float_array()),
    ])
}

fn field(setting_type: ImporterSettingType, default: ImporterSettingValue) -> ImporterSettingField {
    ImporterSettingField::new(setting_type, default)
        .expect("built-in model importer setting must be valid")
}

fn boolean(default: bool) -> ImporterSettingField {
    field(
        ImporterSettingType::Boolean,
        ImporterSettingValue::Boolean(default),
    )
}

fn optional(setting: ImporterSettingField) -> ImporterSettingField {
    field(
        ImporterSettingType::Optional {
            value: Box::new(setting.setting_type().clone()),
            default: setting.default_value().clone(),
        },
        setting.default_value().clone(),
    )
}

fn integer(default: i64, minimum: i64, maximum: i64) -> ImporterSettingField {
    field(
        ImporterSettingType::Integer {
            minimum: Some(minimum),
            maximum: Some(maximum),
        },
        ImporterSettingValue::Integer(default),
    )
}

fn float(default: f64, minimum: Option<f64>, maximum: Option<f64>) -> ImporterSettingField {
    field(
        ImporterSettingType::Float { minimum, maximum },
        ImporterSettingValue::Float(default),
    )
}

fn choice(default: &str, values: &[&str]) -> ImporterSettingField {
    field(
        ImporterSettingType::Choice {
            values: values.iter().map(|value| (*value).to_string()).collect(),
        },
        ImporterSettingValue::String(default.to_string()),
    )
}

fn float_array() -> ImporterSettingType {
    ImporterSettingType::Array {
        element: Box::new(bounded_float(None, None)),
    }
}

fn unit_float() -> ImporterSettingType {
    bounded_float(Some(0.0), Some(1.0))
}

fn nonnegative_float() -> ImporterSettingType {
    bounded_float(Some(0.0), None)
}

fn unit_float_array() -> ImporterSettingType {
    ImporterSettingType::Array {
        element: Box::new(unit_float()),
    }
}

fn nonnegative_float_array() -> ImporterSettingType {
    ImporterSettingType::Array {
        element: Box::new(nonnegative_float()),
    }
}

fn bounded_float(minimum: Option<f64>, maximum: Option<f64>) -> ImporterSettingType {
    ImporterSettingType::Float { minimum, maximum }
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

fn table<const N: usize>(entries: [(&str, ImporterSettingValue); N]) -> ImporterSettingValue {
    ImporterSettingValue::Table(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

#[cfg(test)]
#[path = "tests/settings_schema/mod.rs"]
mod tests;
