#[test]
fn import_all_discovers_uppercase_extension_through_catalog() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("asset.TXT");
    fs::write(&source_path, b"some content").expect("write");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);

    let imported = pipeline.import_all().expect("import all");
    assert_eq!(imported.len(), 1);
    let id = imported[0].asset_id;

    let entry = pipeline.registry().lookup(id).expect("registry entry");
    assert_eq!(entry.id(), id);
    assert_eq!(entry.path(), "assets/asset.TXT");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn registry_construction_rejects_duplicate_extension_ownership() {
    let mut importer_registry = crate::ImporterRegistry::new();
    importer_registry
        .register(crate::CopyImporter)
        .expect("register copy importer");

    assert_eq!(
        importer_registry.register(ConflictingTextImporter),
        Err(crate::ImporterCatalogError::DuplicateExtensionOwner {
            extension: "txt".to_string(),
            owner_id: "copy".to_string(),
            contender_id: "conflicting-text".to_string(),
        })
    );
}

#[test]
fn import_file_unknown_extension_returns_error() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("model.glb");
    fs::write(&source_path, b"glb data").expect("write");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);

    let result = pipeline.import_file(&source_path);
    assert!(result.is_err(), "should fail with no matching importer");
    assert!(
        pipeline
            .registry()
            .lookup_by_path("assets/model.glb")
            .is_none(),
        "unsupported import should not register the source path"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_file_with_options_reports_importer_and_skips_unchanged() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("data.txt");
    fs::write(&source_path, b"stable").expect("write");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);

    let first = pipeline
        .import_file_with_options(
            &source_path,
            ImportOptions {
                force: false,
            },
        )
        .expect("first import");
    let second = pipeline
        .import_file_with_options(&source_path, ImportOptions::default())
        .expect("second import");

    assert_eq!(first.importer_id, "copy");
    assert!(!first.is_skipped());
    assert_eq!(second.asset_id, first.asset_id);
    assert_eq!(second.importer_id, "copy");
    assert!(second.is_skipped());

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn failed_import_restores_registry_manifest_and_cache_outputs() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("broken.fail");
    fs::write(&source_path, b"broken").expect("write");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, FailingAfterWriteImporter);

    let result = pipeline.import_file(&source_path);

    assert!(result.is_err());
    assert!(pipeline.registry().all_entries().is_empty());
    assert!(pipeline.manifest().is_empty());
    assert!(
        !cache_dir.exists()
            || fs::read_dir(&cache_dir)
                .expect("cache dir read")
                .next()
                .is_none(),
        "failed import should remove files created in the cache dir"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn failed_reimport_restores_overwritten_cache_artifact_bytes() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let source_path = asset_dir.join("hero.shrink");
    fs::write(&source_path, "with-child").expect("write valid source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, ShrinkingOutputImporter);
    let primary_id = pipeline
        .import_file(&source_path)
        .expect("first import")
        .asset_id;
    let primary_cache = pipeline
        .output_path(primary_id)
        .expect("primary output path");
    assert_eq!(
        fs::read(&primary_cache).expect("read initial cache artifact"),
        b"with-child"
    );

    fs::write(&source_path, "invalid").expect("write invalid source");
    assert!(pipeline.import_file(&source_path).is_err());

    assert_eq!(
        fs::read(&primary_cache).expect("read restored cache artifact"),
        b"with-child",
        "failed reimport must leave the last successful cache bytes intact"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn load_save_state_round_trip() {
    let project_dir = make_temp_dir();
    let asset_dir = project_dir.join("assets");
    let cache_dir = project_import_cache_dir(&project_dir);
    fs::create_dir_all(&asset_dir).expect("create asset dir");
    fs::create_dir_all(&cache_dir).expect("create cache dir");

    let source_path = asset_dir.join("round_trip.txt");
    fs::write(&source_path, b"round trip data").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);

    let imported = pipeline.import_all().expect("import_all");
    assert_eq!(imported.len(), 1);
    let id = imported[0].asset_id;

    pipeline.save_state().expect("save_state");

    let mut pipeline2 = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);
    pipeline2.load_state().expect("load_state");

    let entry = pipeline2
        .registry()
        .lookup(id)
        .expect("registry lookup after load");
    assert_eq!(entry.path(), "assets/round_trip.txt");

    let manifest_entry = pipeline2
        .manifest()
        .get("assets/round_trip.txt")
        .expect("manifest record after load");
    assert!(!manifest_entry.input_fingerprint.is_empty());

    assert!(
        !pipeline2
            .manifest()
            .needs_reimport(
                "assets/round_trip.txt",
                "copy",
                "v1",
                &manifest_entry.input_fingerprint,
            ),
        "should not need reimport after loading persisted state"
    );

    fs::remove_dir_all(&project_dir).ok();
}

#[test]
fn load_state_missing_files() {
    let project_dir = make_temp_dir();
    let asset_dir = project_dir.join("assets");
    let cache_dir = project_import_cache_dir(&project_dir);
    fs::create_dir_all(&asset_dir).expect("create asset dir");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);
    let source = asset_dir.join("fresh.txt");
    fs::write(&source, b"fresh").expect("write source");
    pipeline.import_file(&source).expect("seed in-memory state");
    assert!(!pipeline.registry().all_entries().is_empty());
    assert!(!pipeline.manifest().is_empty());

    pipeline
        .load_state()
        .expect("load_state should succeed with missing files");
    assert!(pipeline.registry().all_entries().is_empty());
    assert!(pipeline.manifest().is_empty());

    fs::remove_dir_all(&project_dir).ok();
}

#[test]
fn load_state_rejects_malformed_current_manifest() {
    let project_dir = make_temp_dir();
    let asset_dir = project_dir.join("assets");
    let cache_dir = project_import_cache_dir(&project_dir);
    fs::create_dir_all(&asset_dir).expect("create asset dir");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);
    let manifest_path =
        acacia_asset::target_import_manifest_path(&cache_dir, pipeline.target());
    fs::create_dir_all(manifest_path.parent().expect("manifest parent"))
        .expect("create target cache dir");
    fs::write(
        manifest_path,
        format!(
            "schema = {}\nrecords = [",
            acacia_asset::IMPORT_MANIFEST_SCHEMA
        ),
    )
    .expect("write malformed manifest");

    assert!(pipeline.load_state().is_err());

    fs::remove_dir_all(&project_dir).ok();
}

#[cfg(any(feature = "acacia-animation", feature = "acacia-render2d"))]
#[test]
fn acacia_material_imported() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    // Material files use the unified `.acaciadata` envelope with a
    // canonical `type = "..."` header.
    let mat_content = r#"type = "acacia.material.unlit"

[material]
shader = "unlit"

[properties]
base_color = [1.0, 0.0, 0.0, 1.0]
"#;
    let source_path = asset_dir.join("red.acaciadata");
    fs::write(&source_path, mat_content).expect("write material");

    let mut pipeline = pipeline_with_importer(
        &asset_dir,
        &cache_dir,
        crate::AcaciaDataImporter::default(),
    );

    let imported = pipeline.import_all().expect("import_all");
    assert_eq!(imported.len(), 1);

    let id = imported[0].asset_id;
    let cache_file = acacia_asset::target_cache_path(&cache_dir, pipeline.target(), id);
    assert!(cache_file.exists(), "material cache file should exist");

    let cached = fs::read(&cache_file).expect("read cache");
    let value = acacia_binary::binary_value::decode(&cached).expect("decode binary material");
    assert!(value
        .get("properties")
        .and_then(acacia_binary::Value::as_table)
        .is_some_and(|properties| properties.contains_key("base_color")));

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
