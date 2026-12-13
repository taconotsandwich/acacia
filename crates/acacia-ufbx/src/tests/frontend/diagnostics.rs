use super::*;

#[test]
fn morph_disabled_diagnostic_requires_disabled_setting_and_blend_deformers() {
    let morph_fbx = include_bytes!("../../../../acacia-fbx/tests/fixtures/default_morph.fbx");
    let plain_fbx = include_bytes!("../../../../acacia-fbx/tests/fixtures/cube.fbx");

    let with_morphs = build_fbx_document(
        morph_fbx,
        "morph-enabled.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();
    assert_eq!(with_morphs.diagnostics_name, "fbx-test");
    assert!(
        with_morphs.diagnostics.is_empty(),
        "expected no diagnostics when import_morphs is enabled: {:?}",
        with_morphs.diagnostics
    );

    let no_morph_settings = ModelImportSettings {
        import_morphs: false,
        ..Default::default()
    };
    let morphs_disabled = build_fbx_document(
        morph_fbx,
        "morph-disabled.fbx",
        no_morph_settings.clone(),
        &ExternalTextures::new(),
    )
    .unwrap();
    assert_eq!(
        morphs_disabled.diagnostics,
        vec!["mesh 'Body' has blend shapes but import_morphs is disabled"]
    );

    let plain_disabled = build_fbx_document(
        plain_fbx,
        "cube-no-morphs.fbx",
        no_morph_settings,
        &ExternalTextures::new(),
    )
    .unwrap();
    assert!(
        plain_disabled.diagnostics.is_empty(),
        "unexpected morph diagnostic on mesh without blend shapes: {:?}",
        plain_disabled.diagnostics
    );
}

#[test]
fn texture_extension_diagnostic_flags_unsupported_extensions_only() {
    let supported_source = include_str!("../../../tests/fixtures/textured.fbx");
    let supported_scene = crate::load_scene(supported_source.as_bytes(), 1.0, None, None, "fbx-test").unwrap();
    let supported_ctx = execute_request("supported-tex.fbx");
    let settings = ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &supported_ctx).unwrap();
    let supported_doc = build_document(
        &supported_scene,
        &settings,
        "fbx-test",
        &external_textures_for_scene(&supported_scene),
    )
    .unwrap();
    assert_eq!(supported_doc.diagnostics_name, "fbx-test");
    assert!(
        supported_doc.diagnostics.is_empty(),
        "unexpected diagnostics for .png texture: {:?}",
        supported_doc.diagnostics
    );

    let unsupported_source = supported_source.replace("textures/wood.png", "textures/wood.dds");
    let unsupported_scene = crate::load_scene(unsupported_source.as_bytes(), 1.0, None, None, "fbx-test").unwrap();
    let unsupported_ctx = execute_request("unsupported-tex.fbx");
    let unsupported_settings =
        ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &unsupported_ctx).unwrap();
    let unsupported_doc = build_document(
        &unsupported_scene,
        &unsupported_settings,
        "fbx-test",
        &external_textures_for_scene(&unsupported_scene),
    )
    .unwrap();
    assert_eq!(unsupported_doc.diagnostics_name, "fbx-test");
    assert_eq!(
        unsupported_doc.diagnostics,
        vec!["texture reference 'textures/wood.dds' uses an extension outside the built-in image importer set"]
    );
}
