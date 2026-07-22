use super::*;

#[test]
fn importer_rejects_untyped_acaciadata() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("untyped.acaciadata");
    fs::write(&source, "value = 1\n").unwrap();
    let mut context = ImportContext::new(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
    );

    let error = match AcaciaDataImporter::default().import(&mut context) {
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
        ("AnimationClip2D", "acacia-render2d"),
        ("AnimationClip3D", "acacia-animation"),
    ] {
        let source = dir.path().join(format!("{type_name}.acaciadata"));
        fs::write(&source, format!("type = \"{type_name}\"\n")).unwrap();
        let mut context = ImportContext::new(
            AssetId::new(),
            source.to_string_lossy().to_string(),
            dir.path().join("cache").to_string_lossy().to_string(),
        );

        let error = importer
            .import(&mut context)
            .err()
            .expect("disabled clip packages must reject the import");
        assert!(error.to_string().contains(package), "{error}");
    }
}

#[test]
fn importer_keeps_generic_typed_data_available_without_optional_packages() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("material.acaciadata");
    let contents = "type = \"MaterialAsset\"\n";
    fs::write(&source, contents).unwrap();
    let mut context = ImportContext::new(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
    );

    let result = AcaciaDataImporter::for_packages(false, false)
        .import(&mut context)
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

#[test]
#[cfg(not(feature = "acacia-graph"))]
fn graph_remains_reserved_when_package_support_is_not_compiled() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("graph.acaciadata");
    fs::write(&source, b"type = \"Graph\"\nschema = \"acacia.graph.v1\"\n").unwrap();
    let mut context = ImportContext::new(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
    );

    let error = AcaciaDataImporter::default()
        .import(&mut context)
        .err()
        .expect("Graph source must never copy through")
        .to_string();
    assert!(
        error.contains("requires engine package acacia-graph"),
        "{error}"
    );
    assert!(!Path::new(&context.cache_path(context.asset_id)).exists());
}
