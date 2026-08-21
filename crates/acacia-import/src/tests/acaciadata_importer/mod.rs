use super::*;

#[test]
fn importer_rejects_untyped_acaciadata() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("untyped.acaciadata");
    fs::write(&source, "value = 1\n").unwrap();
    let context = crate::test_support::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let error = match AcaciaDataImporter::default().execute(&context) {
        Err(error) => error,
        Ok(_) => panic!("untyped .acaciadata must be rejected"),
    };

    assert!(error
        .to_string()
        .contains(".acaciadata envelope requires a nonempty top-level string `type`"));
}

#[test]
fn importer_requires_enabled_packages_for_specialized_clips() {
    let dir = tempfile::tempdir().unwrap();
    let importer = AcaciaDataImporter::for_packages(false, false);
    for (type_name, package) in [
        ("acacia.animation2d.animationclip2d", "acacia-animation2d"),
        ("acacia.animation3d.animationclip3d", "acacia-animation3d"),
    ] {
        let source = dir.path().join(format!("{type_name}.acaciadata"));
        fs::write(&source, format!("type = \"{type_name}\"\n")).unwrap();
        let context = crate::test_support::execute_request(
            AssetId::new(),
            source.to_string_lossy().to_string(),
            dir.path().join("cache").to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        );

        let error = importer
            .execute(&context)
            .expect_err("disabled clip packages must reject the import");
        assert!(error.to_string().contains(package), "{error}");
    }
}

#[test]
fn importer_keeps_generic_typed_data_available_without_optional_packages() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("material.acaciadata");
    let contents = "type = \"MaterialAsset\"\n";
    fs::write(&source, contents).unwrap();
    let context = crate::test_support::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let result = AcaciaDataImporter::for_packages(false, false)
        .execute(&context)
        .expect("generic typed data must not require an optional package");

    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].type_name, "MaterialAsset");
    let bytes = fs::read(&result.outputs[0].output_path).unwrap();
    assert_eq!(&bytes[..4], b"AVAL");
    let expected: acacia_binary::Value = toml::from_str(contents).unwrap();
    assert_eq!(
        acacia_binary::binary_value::decode(&bytes).unwrap(),
        expected
    );
}

#[cfg(feature = "acacia-animation2d")]
#[test]
fn animation_clip2d_document_requires_canonical_playback_fields() {
    let frame = "[[frames]]\nsprite = \"hero.png#sprite/idle\"\nduration = 0.1\n";
    let missing_repeat = format!(
        "type = \"acacia.animation2d.animationclip2d\"\n\
         schema = \"acacia.animation_clip_2d\"\n\
         direction = \"forward\"\n\
         {frame}"
    );
    let missing_direction = format!(
        "type = \"acacia.animation2d.animationclip2d\"\n\
         schema = \"acacia.animation_clip_2d\"\n\
         repeat_count = 0\n\
         {frame}"
    );
    let unknown_loop_mode = format!(
        "type = \"acacia.animation2d.animationclip2d\"\n\
         schema = \"acacia.animation_clip_2d\"\n\
         repeat_count = 0\n\
         direction = \"forward\"\n\
         loop_mode = \"Loop\"\n\
         {frame}"
    );

    assert!(toml::from_str::<AnimationClip2DDocument>(&missing_repeat).is_err());
    assert!(toml::from_str::<AnimationClip2DDocument>(&missing_direction).is_err());
    assert!(toml::from_str::<AnimationClip2DDocument>(&unknown_loop_mode).is_err());
}

#[cfg(feature = "acacia-animation2d")]
#[test]
fn animation_clip2d_document_requires_exactly_one_duration_per_frame() {
    let missing_duration = "type = \"acacia.animation2d.animationclip2d\"\n\
                            schema = \"acacia.animation_clip_2d\"\n\
                            repeat_count = 0\n\
                            direction = \"forward\"\n\
                            [[frames]]\n\
                            sprite = \"hero.png#sprite/idle\"\n";
    let uniform_duration_field = "type = \"acacia.animation2d.animationclip2d\"\n\
                                  schema = \"acacia.animation_clip_2d\"\n\
                                  frame_duration = 0.1\n\
                                  repeat_count = 0\n\
                                  direction = \"forward\"\n\
                                  [[frames]]\n\
                                  sprite = \"hero.png#sprite/idle\"\n\
                                  duration = 0.1\n";

    assert!(toml::from_str::<AnimationClip2DDocument>(missing_duration).is_err());
    assert!(toml::from_str::<AnimationClip2DDocument>(uniform_duration_field).is_err());
}

#[cfg(feature = "acacia-animation2d")]
#[test]
fn animation_clip2d_importer_rejects_noncanonical_schema_identity() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("wrong-schema.acaciadata");
    fs::write(
        &source,
        "type = \"acacia.animation2d.animationclip2d\"\n\
         schema = \"other.animation_clip_2d\"\n\
         repeat_count = 0\n\
         direction = \"forward\"\n\
         [[frames]]\n\
         sprite = \"hero.png#sprite/idle\"\n\
         duration = 0.1\n",
    )
    .unwrap();
    let context = crate::test_support::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let error = AcaciaDataImporter::for_packages(true, false)
        .execute(&context)
        .expect_err("noncanonical schema identity must be rejected");

    assert!(
        error
            .to_string()
            .contains("schema must be acacia.animation_clip_2d"),
        "{error}"
    );
}

#[test]
#[cfg(not(feature = "acacia-graph"))]
fn graph_remains_reserved_when_package_support_is_not_compiled() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("graph.acaciadata");
    fs::write(&source, b"type = \"Graph\"\nschema = \"acacia.graph.v1\"\n").unwrap();
    let context = crate::test_support::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let error = AcaciaDataImporter::default()
        .execute(&context)
        .err()
        .expect("Graph source must never copy through")
        .to_string();
    assert!(
        error.contains("requires engine package acacia-graph"),
        "{error}"
    );
    assert!(!Path::new(&context.output_path(context.asset_id())).exists());
}
