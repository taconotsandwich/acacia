use std::collections::BTreeMap;

use acacia_asset::{
    ImporterSettingField, ImporterSettingType, ImporterSettingValue, ImporterSettingsSchema,
};

pub fn model_import_settings_schema() -> ImporterSettingsSchema {
    ImporterSettingsSchema::new([
        ("generate_node", boolean(true)),
        ("import_materials", boolean(true)),
        ("import_animations", boolean(true)),
        ("import_skinning", boolean(true)),
        ("import_morphs", boolean(true)),
        (
            "animation_sample_rate",
            float(30.0, Some(1.0), Some(1_000.0)),
        ),
        ("animation_loop", boolean(false)),
        ("scale", float(1.0, Some(f64::EPSILON), None)),
        ("flip_uv_v", boolean(false)),
        (
            "material_pipeline",
            choice("pbr", &["pbr", "unlit", "stylized"]),
        ),
        (
            "cubic_spline",
            choice("resample", &["resample", "keyframes"]),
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
            "lod",
            field(
                ImporterSettingType::Object {
                    fields: lod_fields(),
                },
                table([
                    ("enabled", ImporterSettingValue::Boolean(true)),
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
    fields.insert("base_color".to_string(), float_array());
    fields.insert("alpha_mode".to_string(), ImporterSettingType::String);
    fields.insert("metallic".to_string(), unit_float());
    fields.insert("roughness".to_string(), unit_float());
    fields.insert("emissive_color".to_string(), float_array());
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
        "metallic_roughness_texture",
        "occlusion_texture",
        "emissive_texture",
        "alpha_texture",
    ] {
        fields.insert(name.to_string(), ImporterSettingType::String);
    }
    fields.insert("shade_color".to_string(), float_array());
    fields.insert("rim_color".to_string(), float_array());
    fields.insert("outline_color".to_string(), float_array());
    for name in [
        "shadow_strength",
        "shadow_threshold",
        "shadow_softness",
        "matcap_strength",
        "rim_strength",
        "rim_width",
        "outline_width",
    ] {
        fields.insert(name.to_string(), nonnegative_float());
    }
    fields.insert("double_sided".to_string(), ImporterSettingType::Boolean);
    fields
}

fn lod_fields() -> BTreeMap<String, ImporterSettingType> {
    BTreeMap::from([
        ("enabled".to_string(), ImporterSettingType::Boolean),
        ("target_ratios".to_string(), float_array()),
        ("target_error".to_string(), nonnegative_float()),
        ("screen_thresholds".to_string(), float_array()),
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
        element: Box::new(ImporterSettingType::Float {
            minimum: None,
            maximum: None,
        }),
    }
}

fn unit_float() -> ImporterSettingType {
    ImporterSettingType::Float {
        minimum: Some(0.0),
        maximum: Some(1.0),
    }
}

fn nonnegative_float() -> ImporterSettingType {
    ImporterSettingType::Float {
        minimum: Some(0.0),
        maximum: None,
    }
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
mod tests {
    use super::*;

    #[test]
    fn model_defaults_are_complete_and_share_one_schema() {
        let schema = model_import_settings_schema();
        let defaults = schema.defaults();

        schema.validate(&defaults).unwrap();
        assert_eq!(
            defaults.get("material_pipeline"),
            Some(&ImporterSettingValue::String("pbr".to_string()))
        );
        assert!(matches!(
            defaults.get("materials"),
            Some(ImporterSettingValue::Table(materials)) if materials.is_empty()
        ));
        assert!(matches!(
            defaults.get("lod"),
            Some(ImporterSettingValue::Table(lod))
                if lod.get("target_ratios") == Some(&floats(&[0.5, 0.25]))
        ));
    }
}
