use super::*;
use crate::{
    CubicSplineMode, MaterialPipeline, ModelImportCapabilities, ModelImportSettings,
    decode_model_import_settings,
};
use acacia_asset::ImporterSettings;

#[test]
fn lightmap_uv_generation_is_opt_in_and_padding_is_in_texels() {
    for capabilities in [
        ModelImportCapabilities::full(),
        ModelImportCapabilities::fbx(true, true),
        ModelImportCapabilities::obj(true),
    ] {
        let schema = model_import_settings_schema(capabilities);
        let defaults = schema.defaults();
        let decoded = decode_model_import_settings(&defaults, capabilities).unwrap();
        assert_eq!(
            decoded.lightmap_uvs,
            crate::LightmapUvImportSettings::default()
        );
        let mut absent = defaults.values().clone();
        for key in [
            "generate_lightmap_uvs",
            "lightmap_uv_padding",
            "lightmap_uv_resolution",
        ] {
            absent.remove(key);
        }
        assert_eq!(
            decode_model_import_settings(&ImporterSettings::new(absent).unwrap(), capabilities)
                .unwrap()
                .lightmap_uvs,
            crate::LightmapUvImportSettings::default()
        );
        let mut values = defaults.values().clone();
        values.insert(
            "generate_lightmap_uvs".into(),
            ImporterSettingValue::Boolean(true),
        );
        values.insert(
            "lightmap_uv_padding".into(),
            ImporterSettingValue::Integer(6),
        );
        values.insert(
            "lightmap_uv_resolution".into(),
            ImporterSettingValue::Integer(128),
        );
        let decoded = decode_model_import_settings(
            &ImporterSettings::new(values.clone()).unwrap(),
            capabilities,
        )
        .unwrap();
        assert!(decoded.lightmap_uvs.generate_lightmap_uvs);
        assert_eq!(decoded.lightmap_uvs.padding_texels, 6);
        assert_eq!(decoded.lightmap_uvs.resolution, 128);
        values.insert(
            "lightmap_uv_padding".into(),
            ImporterSettingValue::Integer(64),
        );
        let error =
            decode_model_import_settings(&ImporterSettings::new(values).unwrap(), capabilities)
                .unwrap_err();
        assert!(error.to_string().contains("$.lightmap_uv_padding"));
    }
}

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
fn absent_morph_binding_overrides_materialize_for_every_model_format() {
    for capabilities in [
        ModelImportCapabilities::gltf(true, true),
        ModelImportCapabilities::fbx(true, true),
        ModelImportCapabilities::obj(true),
    ] {
        let schema = model_import_settings_schema(capabilities);
        let mut values = schema.defaults().values().clone();
        values.remove("morph_bindings");
        let stored = ImporterSettings::new(values).unwrap();

        schema.validate(&stored).unwrap();
        let materialized = schema.materialize_optional_defaults(&stored).unwrap();
        assert!(matches!(
            materialized.get("morph_bindings"),
            Some(ImporterSettingValue::Table(bindings)) if bindings.is_empty()
        ));
        assert!(
            decode_model_import_settings(&materialized, capabilities)
                .unwrap()
                .morph_bindings
                .is_empty()
        );
    }
}

#[test]
fn explicit_morph_binding_overrides_survive_materialization() {
    let capabilities = ModelImportCapabilities::fbx(true, true);
    let schema = model_import_settings_schema(capabilities);
    let mut values = schema.defaults().values().clone();
    values.insert(
        "morph_bindings".to_string(),
        table([(
            "Face",
            ImporterSettingValue::String("CharacterFaceMorphs".to_string()),
        )]),
    );
    let stored = ImporterSettings::new(values).unwrap();

    let materialized = schema.materialize_optional_defaults(&stored).unwrap();
    let decoded = decode_model_import_settings(&materialized, capabilities).unwrap();

    assert_eq!(
        decoded.morph_bindings.get("Face").map(String::as_str),
        Some("CharacterFaceMorphs")
    );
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
fn decoder_accepts_absent_optional_material_references() {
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
    let error = decode_model_import_settings(&ImporterSettings::new(values).unwrap(), capabilities)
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
    let error = decode_model_import_settings(&ImporterSettings::new(values).unwrap(), capabilities)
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
    let error = decode_model_import_settings(&ImporterSettings::new(values).unwrap(), capabilities)
        .unwrap_err();
    assert!(error.to_string().contains("identical lengths"));
}
