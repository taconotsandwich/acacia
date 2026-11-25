#[test]
fn import_all_discovers_uppercase_extension_through_catalog() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();

    let source_path = asset_dir.join("asset.TXT");
    fs::write(&source_path, b"some content").expect("write");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, CopyImporter::default());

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
    let copy = acacia_asset::ImporterCatalogEntry::from_importer(
        &CopyImporter::default(),
        acacia_asset::ImporterImplementation::BuiltIn,
        "acacia-test-engine",
    )
    .expect("copy declaration");
    let conflicting = conflicting_text_catalog_entry();

    assert_eq!(
        acacia_asset::ImporterCatalog::new(vec![copy, conflicting]),
        Err(crate::ImporterCatalogError::DuplicateExtensionOwner {
            extension: "txt".to_string(),
            owner_id: "copy".to_string(),
            contender_id: "conflicting-text".to_string(),
        })
    );
}

#[test]
fn unsupported_extension_rejection_has_no_source_key() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();

    let source_path = asset_dir.join("model.glb");
    fs::write(&source_path, b"glb data").expect("write");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, CopyImporter::default());

    let failure = pipeline
        .import_file(&source_path)
        .expect_err("unsupported extension must return a structured failure");

    assert_eq!(
        failure.phase(),
        acacia_import_protocol::ImportFailurePhase::Preparation
    );
    assert_eq!(
        failure.kind(),
        acacia_import_protocol::ImportFailureKind::InvalidInput
    );
    let acacia_import_protocol::ImportFailureContext::Source {
        source_key,
        importer_id,
        ..
    } = failure.context()
    else {
        panic!("unsupported extension must retain source failure context");
    };
    assert!(source_key.is_none());
    assert!(importer_id.is_none());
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
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();

    let source_path = asset_dir.join("data.txt");
    fs::write(&source_path, b"stable").expect("write");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, CopyImporter::default());

    let first = pipeline
        .import_file_with_options(&source_path, ImportOptions { force: false })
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
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();

    let source_path = asset_dir.join("broken.fail");
    fs::write(&source_path, b"broken").expect("write");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, FailingAfterWriteImporter);

    let failure = pipeline
        .import_file(&source_path)
        .expect_err("failing importer must return a structured failure");

    assert_eq!(
        failure.phase(),
        acacia_import_protocol::ImportFailurePhase::Execution
    );
    assert_eq!(
        failure.kind(),
        acacia_import_protocol::ImportFailureKind::ImporterRejected
    );
    assert_eq!(failure.target(), &pipeline.target);
    let acacia_import_protocol::ImportFailureContext::Action {
        source_path: failed_path,
        action,
    } = failure.context()
    else {
        panic!("execution failure must preserve its complete action");
    };
    assert_eq!(failed_path, source_path.to_str().unwrap());
    assert_eq!(
        action.primary().source_key().as_str(),
        "project://assets/broken.fail"
    );
    assert_eq!(action.importer().importer_id(), "failing-after-write");
    assert!(failure.message().contains("forced failure"));
    assert!(pipeline.registry().all_entries().is_empty());
    assert!(pipeline.manifest().is_empty());
    drop(pipeline);
    assert!(acacia_asset::ProjectImportStore::open(&cache_dir)
        .expect("open store after failure")
        .generation_sha256()
        .is_none());

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn failed_reimport_keeps_last_published_object_unchanged() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();
    let source_path = asset_dir.join("hero.shrink");
    fs::write(&source_path, "with-child").expect("write valid source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, ShrinkingOutputImporter);
    let primary_id = pipeline
        .import_file(&source_path)
        .expect("first import")
        .asset_id;
    let primary_object = pipeline
        .output_path(primary_id)
        .expect("resolve primary output")
        .expect("primary output path");
    assert_eq!(
        fs::read(&primary_object).expect("read initial object"),
        b"with-child"
    );

    fs::write(&source_path, "invalid").expect("write invalid source");
    assert!(pipeline.import_file(&source_path).is_err());

    assert_eq!(
        fs::read(&primary_object).expect("read last published object"),
        b"with-child",
        "failed reimport must leave the last published object intact"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn load_save_state_round_trip() {
    let project_dir = make_temp_dir();
    let asset_dir = project_dir.join("assets");
    fs::create_dir_all(&asset_dir).expect("create asset dir");

    let source_path = asset_dir.join("round_trip.txt");
    fs::write(&source_path, b"round trip data").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &project_dir, CopyImporter::default());

    let imported = pipeline.import_all().expect("import_all");
    assert_eq!(imported.len(), 1);
    let id = imported[0].asset_id;

    pipeline.save_state().expect("save_state");

    let mut pipeline2 = pipeline_with_importer(&asset_dir, &project_dir, CopyImporter::default());
    pipeline2.load_state().expect("load_state");

    let entry = pipeline2
        .registry()
        .lookup(id)
        .expect("registry lookup after load");
    assert_eq!(entry.path(), "assets/round_trip.txt");

    let source_key = acacia_asset::AssetKey::project("round_trip.txt").unwrap();
    let manifest_entry = pipeline2
        .manifest()
        .get(&source_key)
        .expect("manifest record after load");
    assert_eq!(manifest_entry.action.sha256().as_str().len(), 64);

    assert!(
        pipeline2
            .stale_assets()
            .expect("evaluate loaded action")
            .is_empty(),
        "the persisted complete action should remain current after loading state"
    );

    fs::remove_dir_all(&project_dir).ok();
}

#[test]
fn malformed_current_manifest_is_rejected() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    let mut pipeline = pipeline_with_importer(&asset_dir, &project_root, CopyImporter::default());
    pipeline.load_state().expect("load fresh state");
    pipeline.save_state().expect("commit target manifest");

    let store = acacia_asset::ProjectImportStore::open(&project_root).expect("open store");
    let generation = store.generation_sha256().expect("generation");
    let manifest_path = store
        .root()
        .join("generations")
        .join(generation.as_str())
        .join("manifests")
        .join(format!("{}.toml", pipeline.target.cache_key()));
    fs::write(
        manifest_path,
        format!(
            "schema = {}\nrecords = [",
            acacia_asset::IMPORT_MANIFEST_SCHEMA
        ),
    )
    .expect("corrupt manifest");

    let mut reloaded = pipeline_with_importer(&asset_dir, &project_root, CopyImporter::default());
    let failure = reloaded
        .load_state()
        .expect_err("malformed state must fail preparation");
    assert_eq!(
        failure.phase(),
        acacia_import_protocol::ImportFailurePhase::Preparation
    );
    assert_eq!(
        failure.kind(),
        acacia_import_protocol::ImportFailureKind::StoreRejected
    );
    assert_eq!(failure.target(), &reloaded.target);
    assert_eq!(
        failure.context(),
        &acacia_import_protocol::ImportFailureContext::Project {
            project_root: project_root.to_string_lossy().into_owned(),
        }
    );

    fs::remove_dir_all(project_root).ok();
}

#[test]
fn save_state_classifies_registry_rejection_as_project_publication_failure() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    let mut pipeline = pipeline_with_importer(&asset_dir, &project_root, CopyImporter::default());
    pipeline.load_state().expect("load fresh state");

    let source_id = AssetId::new();
    pipeline.registry = acacia_asset::AssetRegistry::from_toml(&format!(
        r#"
schema = 1

[[assets]]
id = "{source_id}"
path = "assets/unowned.txt"
key = "project://assets/unowned.txt"
type_name = "acacia.loader.text"

[assets.importer]
importer_id = "unavailable"

[assets.importer.settings]
"#
    ))
    .expect("construct registry with a catalog-unowned importer");

    let failure = pipeline
        .save_state()
        .expect_err("invalid registry must fail publication");
    assert_eq!(
        failure.phase(),
        acacia_import_protocol::ImportFailurePhase::Publication
    );
    assert_eq!(
        failure.kind(),
        acacia_import_protocol::ImportFailureKind::StoreRejected
    );
    assert_eq!(failure.target(), &pipeline.target);
    assert_eq!(
        failure.context(),
        &acacia_import_protocol::ImportFailureContext::Project {
            project_root: project_root.to_string_lossy().into_owned(),
        }
    );
    assert!(failure.message().contains("unavailable"));

    fs::remove_dir_all(project_root).ok();
}

#[test]
fn stale_assets_returns_sources_with_changed_primary_inputs() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    let source = asset_dir.join("item.txt");
    fs::write(&source, b"initial").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &project_root, CopyImporter::default());
    pipeline.import_all().expect("initial import");
    assert!(pipeline.stale_assets().expect("fresh actions").is_empty());

    fs::write(&source, b"changed content").expect("change source");
    assert_eq!(pipeline.stale_assets().expect("changed action").len(), 1);

    fs::remove_dir_all(project_root).ok();
}

#[cfg(any(feature = "acacia-animation3d", feature = "acacia-rendering2d"))]
#[test]
fn acacia_material_imported() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();

    // Material files use the unified `.acaciadata` envelope with a
    // canonical `type = "..."` header.
    let mat_content = r#"type = "acacia.material.unlitmaterial"

[material]
shader = "unlit"

[properties]
base_color = [1.0, 0.0, 0.0, 1.0]
"#;
    let source_path = asset_dir.join("red.acaciadata");
    fs::write(&source_path, mat_content).expect("write material");

    let mut pipeline =
        pipeline_with_importer(&asset_dir, &cache_dir, crate::AcaciaDataImporter::test_default());

    let imported = pipeline.import_all().expect("import_all");
    assert_eq!(imported.len(), 1);

    let id = imported[0].asset_id;
    let cache_file = resolved_output_path(&pipeline, id);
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

#[cfg(feature = "acacia-rendering")]
#[test]
fn an_image_imported_by_the_previous_image_algorithm_reimports() {
    // The image importer before textures kept straight alpha and off-grid
    // extents kept their pixels.
    const PREVIOUS_IMAGE_ALGORITHM: &str = "atex-binary-value-acaciadata";
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    let source = asset_dir.join("icon.png");
    let mut png = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut png),
        &[255, 255, 255, 192].repeat(13 * 10),
        13,
        10,
        image::ExtendedColorType::Rgba8,
    )
    .expect("encode icon");
    fs::write(&source, png).expect("write icon");
    let target = acacia_asset::ImportTarget::default();

    let mut pipeline = pipeline_with_packages(
        &asset_dir,
        &project_root,
        target.clone(),
        ["acacia-rendering"],
    );
    pipeline.load_state().expect("load fresh state");
    let id = pipeline.import_file(&source).expect("import icon").asset_id;
    let manifest = pipeline.manifest.to_toml().expect("serialize manifest");
    let current = format!(
        "\"{}\"",
        acacia_rendering_import::IMAGE_IMPORTER_ALGORITHM
    );
    assert_eq!(
        manifest.matches(&current).count(),
        2,
        "the record names the image algorithm as its version and its variant"
    );
    pipeline.manifest = acacia_asset::ImportManifest::from_toml(
        &manifest.replace(&current, &format!("\"{PREVIOUS_IMAGE_ALGORITHM}\"")),
    )
    .expect("record the previous image algorithm");
    pipeline.save_state().expect("save the previous record");

    let mut reloaded =
        pipeline_with_packages(&asset_dir, &project_root, target, ["acacia-rendering"]);
    reloaded.load_state().expect("load the previous record");
    assert_eq!(
        reloaded.stale_assets().expect("evaluate the previous record"),
        vec![id],
        "an image imported by the previous algorithm must be stale"
    );

    let outcome = reloaded.import_file(&source).expect("reimport icon");
    assert!(outcome.executed);
    let source_key = acacia_asset::AssetKey::project("icon.png").unwrap();
    let record = reloaded.manifest().get(&source_key).expect("icon record");
    assert_eq!(
        record.action.importer().algorithm_version(),
        acacia_rendering_import::IMAGE_IMPORTER_ALGORITHM
    );
    assert!(reloaded
        .stale_assets()
        .expect("evaluate the new record")
        .is_empty());

    fs::remove_dir_all(project_root).ok();
}
