use std::collections::BTreeMap;

use acacia_asset::ImporterSettingValue;

use super::*;

#[test]
fn disabled_materials_reject_non_default_texture_color_space() {
    let settings = ModelImportSettings {
        import_materials: false,
        texture_color_space: Some(TextureColorSpace::Srgb),
        ..ModelImportSettings::default()
    };

    let error = validate_model_settings(&settings, ModelImportCapabilities::gltf(true, true))
        .expect_err("non-default texture_color_space must fail when materials are disabled");
    assert!(error.to_string().contains("$.import_materials"), "{error}");
}

#[test]
fn validate_alpha_mode_accepts_blend_and_rejects_unknown_modes() {
    validate_alpha_mode("$.materials.Body", "opaque").expect("opaque is valid");
    validate_alpha_mode("$.materials.Body", "blend").expect("blend is valid");
    validate_alpha_mode("$.materials.Body", "cutoff:0.5").expect("bounded cutoff is valid");
    validate_alpha_mode("$.materials.Body", "additive").expect_err("unknown alpha mode must fail");
}

#[test]
fn color_array_decodes_four_rgba_components() {
    let values = BTreeMap::from([(
        "base_color".to_string(),
        ImporterSettingValue::Array(vec![
            ImporterSettingValue::Float(0.25),
            ImporterSettingValue::Float(0.5),
            ImporterSettingValue::Float(0.75),
            ImporterSettingValue::Float(1.0),
        ]),
    )]);
    let color = color_array(&values, "base_color", "$.materials.Body").expect("valid RGBA array");
    assert_eq!(color, acacia_core::Color::new(0.25, 0.5, 0.75, 1.0));
}

#[test]
fn disabled_animations_reject_animation_loop_and_unsupported_morphs() {
    let looping_disabled = ModelImportSettings {
        import_animations: false,
        animation_loop: true,
        ..ModelImportSettings::default()
    };
    let error = validate_model_settings(&looping_disabled, ModelImportCapabilities::gltf(true, true))
        .expect_err("animation_loop=true must fail when import_animations is false");
    assert!(error.to_string().contains("$.import_animations"), "{error}");

    let morph_only = ModelImportSettings {
        import_animations: false,
        import_skinning: false,
        import_morphs: true,
        ..ModelImportSettings::default()
    };
    let cap_error = validate_model_settings(&morph_only, ModelImportCapabilities::gltf(false, true))
        .expect_err("import_morphs=true must fail without animation capability");
    assert!(cap_error.to_string().contains("animation"), "{cap_error}");
}
