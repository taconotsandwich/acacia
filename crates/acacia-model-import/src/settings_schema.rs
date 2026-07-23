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
        ("scale", float(1.0, Some(f64::EPSILON), None)),
        ("flip_uv_v", boolean(false)),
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
        "metallic_roughness_texture",
        "occlusion_texture",
        "emissive_texture",
        "alpha_texture",
    ] {
        fields.insert(name.to_string(), ImporterSettingType::String);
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
mod tests {
    use super::*;
    use crate::{
        decode_model_import_settings, CubicSplineMode, MaterialPipeline, ModelImportCapabilities,
        ModelImportSettings,
    };
    use acacia_asset::ImporterSettings;

    #[test]
    fn model_defaults_are_complete_and_share_one_schema() {
        let capabilities = ModelImportCapabilities::full();
        let schema = model_import_settings_schema(capabilities);
        let defaults = schema.defaults();

        schema.validate(&defaults).unwrap();
        assert_eq!(
            decode_model_import_settings(&defaults, capabilities).unwrap(),
            ModelImportSettings::default()
        );
        assert_eq!(
            defaults.get("material_pipeline"),
            Some(&ImporterSettingValue::String("pbr".to_string()))
        );
        assert_eq!(
            defaults.get("animation_loop"),
            Some(&ImporterSettingValue::Boolean(false))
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

    #[test]
    fn decoder_consumes_selected_catalog_settings() {
        let capabilities = ModelImportCapabilities::full();
        let mut values = model_import_settings_schema(capabilities)
            .defaults()
            .values()
            .clone();
        values.insert("scale".to_string(), ImporterSettingValue::Float(2.5));
        values.insert(
            "material_pipeline".to_string(),
            ImporterSettingValue::String("unlit".to_string()),
        );
        values.insert(
            "cubic_spline".to_string(),
            ImporterSettingValue::String("keyframes".to_string()),
        );
        values.insert(
            "textures".to_string(),
            table([(
                "albedo.png",
                ImporterSettingValue::String("project://textures/albedo.png".to_string()),
            )]),
        );
        let settings = ImporterSettings::new(values).unwrap();

        let decoded = decode_model_import_settings(&settings, capabilities).unwrap();

        assert_eq!(decoded.scale, 2.5);
        assert_eq!(decoded.material_pipeline, MaterialPipeline::Unlit);
        assert_eq!(decoded.cubic_spline, CubicSplineMode::Keyframes);
        assert_eq!(
            decoded.textures.get("albedo.png").map(String::as_str),
            Some("project://textures/albedo.png")
        );
    }

    #[test]
    fn decoder_requires_and_consumes_complete_material_objects() {
        let capabilities = ModelImportCapabilities::full();
        let mut values = model_import_settings_schema(capabilities)
            .defaults()
            .values()
            .clone();
        values.insert(
            "materials".to_string(),
            table([(
                "Body",
                table([
                    ("base_color", floats(&[1.0, 0.5, 0.25, 1.0])),
                    (
                        "alpha_mode",
                        ImporterSettingValue::String("opaque".to_string()),
                    ),
                    ("metallic", ImporterSettingValue::Float(0.25)),
                    ("roughness", ImporterSettingValue::Float(0.5)),
                    ("emissive_color", floats(&[0.0, 0.0, 0.0])),
                    ("emissive_strength", ImporterSettingValue::Float(0.0)),
                    ("tiling", floats(&[1.0, 1.0])),
                    ("offset", floats(&[0.0, 0.0])),
                    (
                        "albedo_texture",
                        ImporterSettingValue::String("   ".to_string()),
                    ),
                    (
                        "normal_texture",
                        ImporterSettingValue::String(
                            "  project://textures/body-normal.png  ".to_string(),
                        ),
                    ),
                    ("shade_texture", ImporterSettingValue::String(String::new())),
                    (
                        "shade_mask_texture",
                        ImporterSettingValue::String(String::new()),
                    ),
                    (
                        "matcap_texture",
                        ImporterSettingValue::String(String::new()),
                    ),
                    (
                        "matcap_mask_texture",
                        ImporterSettingValue::String(String::new()),
                    ),
                    (
                        "metallic_roughness_texture",
                        ImporterSettingValue::String(String::new()),
                    ),
                    (
                        "occlusion_texture",
                        ImporterSettingValue::String(String::new()),
                    ),
                    (
                        "emissive_texture",
                        ImporterSettingValue::String(String::new()),
                    ),
                    ("alpha_texture", ImporterSettingValue::String(String::new())),
                    ("shade_color", floats(&[0.0, 0.0, 0.0, 1.0])),
                    ("rim_color", floats(&[1.0, 1.0, 1.0, 1.0])),
                    ("outline_color", floats(&[0.0, 0.0, 0.0, 1.0])),
                    ("shadow_strength", ImporterSettingValue::Float(0.0)),
                    ("shadow_threshold", ImporterSettingValue::Float(0.5)),
                    ("shadow_softness", ImporterSettingValue::Float(0.1)),
                    ("matcap_strength", ImporterSettingValue::Float(0.0)),
                    ("rim_strength", ImporterSettingValue::Float(0.0)),
                    ("rim_width", ImporterSettingValue::Float(1.0)),
                    ("outline_width", ImporterSettingValue::Float(0.0)),
                    ("double_sided", ImporterSettingValue::Boolean(false)),
                ]),
            )]),
        );
        let decoded =
            decode_model_import_settings(&ImporterSettings::new(values).unwrap(), capabilities)
                .unwrap();
        let material = decoded.materials.get("Body").unwrap();

        assert_eq!(material.albedo_texture, None);
        assert_eq!(
            material.normal_texture.as_deref(),
            Some("project://textures/body-normal.png")
        );
    }

    #[test]
    fn decoder_rejects_texture_keys_with_the_same_canonical_form() {
        let capabilities = ModelImportCapabilities::full();
        let mut values = model_import_settings_schema(capabilities)
            .defaults()
            .values()
            .clone();
        values.insert(
            "textures".to_string(),
            table([
                (
                    "textures\\body.png",
                    ImporterSettingValue::String("project://textures/a.png".to_string()),
                ),
                (
                    "textures/body.png",
                    ImporterSettingValue::String("project://textures/b.png".to_string()),
                ),
            ]),
        );
        let error =
            decode_model_import_settings(&ImporterSettings::new(values).unwrap(), capabilities)
                .unwrap_err();

        assert!(error.to_string().contains("normalize to the same key"));
    }

    #[test]
    fn unsupported_animation_settings_are_rejected_without_force_disabling() {
        let capabilities = ModelImportCapabilities::obj(true);
        let schema = model_import_settings_schema(capabilities);
        let decoded = decode_model_import_settings(&schema.defaults(), capabilities).unwrap();
        assert!(!decoded.import_animations);
        assert!(!decoded.import_skinning);
        assert!(!decoded.import_morphs);

        let mut values = schema.defaults().values().clone();
        values.insert(
            "import_animations".to_string(),
            ImporterSettingValue::Boolean(true),
        );
        let error =
            decode_model_import_settings(&ImporterSettings::new(values).unwrap(), capabilities)
                .unwrap_err();
        assert!(error.to_string().contains("does not support animation"));
    }

    #[test]
    fn lod_cardinality_is_a_semantic_error() {
        let capabilities = ModelImportCapabilities::full();
        let schema = model_import_settings_schema(capabilities);
        let mut values = schema.defaults().values().clone();
        values.insert(
            "lod".to_string(),
            table([
                ("enabled", ImporterSettingValue::Boolean(true)),
                ("target_ratios", floats(&[0.25, 0.5])),
                ("target_error", ImporterSettingValue::Float(0.02)),
                ("screen_thresholds", floats(&[0.4])),
            ]),
        );
        let error =
            decode_model_import_settings(&ImporterSettings::new(values).unwrap(), capabilities)
                .unwrap_err();
        assert!(error.to_string().contains("identical lengths"));
    }
}
