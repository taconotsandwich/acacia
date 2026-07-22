#[test]
fn import_all_discovers_uppercase_extension_through_catalog() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("asset.TXT");
    fs::write(&source_path, b"some content").expect("write");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

    let imported = pipeline.import_all().expect("import all");
    assert_eq!(imported.len(), 1);
    let id = imported[0];

    let entry = pipeline.registry().lookup(id).expect("registry entry");
    assert_eq!(entry.id, id);
    assert_eq!(entry.path, "assets/asset.TXT");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn pipeline_registration_rejects_duplicate_extension_ownership() {
    let mut pipeline = ImportPipeline::new("assets", "cache");
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

    assert_eq!(
        pipeline.register_importer(ConflictingTextImporter),
        Err(crate::ImporterRegistrationError::DuplicateExtensionOwner {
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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

    let first = pipeline
        .import_file_with_options(
            &source_path,
            ImportOptions {
                force: false,
                importer_id: Some("copy".to_string()),
            },
        )
        .expect("first import");
    let second = pipeline
        .import_file_with_options(&source_path, ImportOptions::default())
        .expect("second import");

    assert_eq!(first.importer_id, "copy");
    assert!(!first.skipped);
    assert_eq!(second.asset_id, first.asset_id);
    assert_eq!(second.importer_id, "copy");
    assert!(second.skipped);

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn forced_importer_must_exist_and_support_extension() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("image.png");
    fs::write(&source_path, b"image").expect("write");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");
    pipeline
        .register_importer(StubTextureImporter)
        .expect("register texture importer");

    let missing = pipeline.import_file_with_options(
        &source_path,
        ImportOptions {
            force: false,
            importer_id: Some("missing".to_string()),
        },
    );
    assert!(missing.is_err());

    let unsupported = pipeline.import_file_with_options(
        &source_path,
        ImportOptions {
            force: false,
            importer_id: Some("copy".to_string()),
        },
    );
    assert!(unsupported.is_err());
    assert!(
        pipeline
            .registry()
            .lookup_by_path("assets/image.png")
            .is_none(),
        "failed forced imports should not register the source path"
    );

    let imported = pipeline
        .import_file_with_options(
            &source_path,
            ImportOptions {
                force: false,
                importer_id: Some(std::any::type_name::<StubTextureImporter>().to_string()),
            },
        )
        .expect("forced stub importer");
    assert_eq!(imported.source_path, "image.png");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn failed_import_restores_registry_manifest_and_cache_outputs() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("broken.fail");
    fs::write(&source_path, b"broken").expect("write");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(FailingAfterWriteImporter)
        .expect("register failing importer");

    let result = pipeline.import_file(&source_path);

    assert!(result.is_err());
    assert!(pipeline.registry().all_entries().is_empty());
    assert!(pipeline.manifest().get(AssetId::new()).is_none());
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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(ShrinkingOutputImporter)
        .expect("register shrinking importer");
    let primary_id = pipeline.import_file(&source_path).expect("first import");
    let primary_cache = pipeline.cache_path(primary_id);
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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

    let imported = pipeline.import_all().expect("import_all");
    assert_eq!(imported.len(), 1);
    let id = imported[0];

    pipeline.save_state().expect("save_state");

    let mut pipeline2 = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline2
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");
    pipeline2.load_state().expect("load_state");

    let entry = pipeline2
        .registry()
        .lookup(id)
        .expect("registry lookup after load");
    assert_eq!(entry.path, "assets/round_trip.txt");

    let manifest_entry = pipeline2
        .manifest()
        .get(id)
        .expect("manifest entry after load");
    assert!(!manifest_entry.input_fingerprint.is_empty());

    assert!(
        !pipeline2
            .manifest()
            .needs_reimport(id, "desktop", &manifest_entry.input_fingerprint),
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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

    pipeline
        .load_state()
        .expect("load_state should succeed with missing files");
    assert!(pipeline.registry().all_entries().is_empty());

    fs::remove_dir_all(&project_dir).ok();
}

#[test]
fn load_state_rejects_corrupt_toml_state() {
    let project_dir = make_temp_dir();
    let asset_dir = project_dir.join("assets");
    let cache_dir = project_import_cache_dir(&project_dir);
    fs::create_dir_all(&asset_dir).expect("create asset dir");
    fs::create_dir_all(&cache_dir).expect("create cache dir");
    fs::write(project_dir.join("assets.registry"), "[[asset]\nid =").expect("write registry");
    fs::write(cache_dir.join("import.manifest"), "[[entry]\nasset_id =").expect("write manifest");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::AcaciaDataImporter::default())
        .expect("register acaciadata importer");

    let imported = pipeline.import_all().expect("import_all");
    assert_eq!(imported.len(), 1);

    let id = imported[0];
    let cache_file = cache_dir.join("desktop").join(format!("{}.bin", id));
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
