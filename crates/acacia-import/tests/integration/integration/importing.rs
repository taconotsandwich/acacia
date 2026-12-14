/// Verification: place files, import, verify outputs and manifest;
/// modify one file, re-import, verify only the changed file's action updated.
///
/// `import_all` returns an outcome for every source it processed. Staleness
/// detection is performed via `stale_assets()` and by comparing the strict
/// source records before and after the second import.
#[test]
fn import_modify_reimport_only_changed() {
    let asset_dir = make_temp_dir("assets");

    // Write two source files.
    let path_a = asset_dir.join("data_a.txt");
    let path_b = asset_dir.join("data_b.txt");
    fs::write(&path_a, b"content of A").expect("write data_a.txt");
    fs::write(&path_b, b"content of B").expect("write data_b.txt");

    let service = test_service(&asset_dir);
    // --- First import ---
    let first_outcomes = service.import_all().expect("first import_all");
    assert_eq!(
        first_outcomes.len(),
        2,
        "first import should process both files"
    );
    assert!(first_outcomes.iter().all(|outcome| outcome.executed));

    // Identify which AssetId belongs to which file via the registry.
    let registry = registry_snapshot(&service);
    let id_a = registry
        .lookup_by_path("assets/data_a.txt")
        .expect("registry entry for data_a.txt")
        .id();
    let id_b = registry
        .lookup_by_path("assets/data_b.txt")
        .expect("registry entry for data_b.txt")
        .id();

    let entry_a_first = import_record(&service, "assets/data_a.txt");
    let entry_b_first = import_record(&service, "assets/data_b.txt");

    // Exact object paths are resolved by the project import store from manifest digests.
    let artifact_a = resolved_output_path(&service, id_a);
    let artifact_b = resolved_output_path(&service, id_b);
    assert!(artifact_a.exists(), "artifact for data_a.txt should exist");
    assert!(artifact_b.exists(), "artifact for data_b.txt should exist");
    assert_eq!(
        primary_output(&entry_a_first, id_a).dependencies,
        Vec::new()
    );
    assert_eq!(
        primary_output(&entry_b_first, id_b).dependencies,
        Vec::new()
    );

    // Second import with no changes.
    let stale_before_modify = service.stale_assets().expect("stale_assets before modify");
    assert!(
        stale_before_modify.is_empty(),
        "no assets should be stale immediately after a fresh import"
    );

    let project_root = asset_dir.parent().expect("project root");
    let store_before = acacia_asset::ProjectImportStore::open(project_root).expect("open baseline store");
    let generation_before = store_before
        .generation_sha256()
        .cloned()
        .expect("baseline generation");
    let head_bytes_before = fs::read(store_before.head_path()).expect("read baseline HEAD");

    // import_all still returns every source, while outcomes identify skipped imports.
    let second_outcomes = service.import_all().expect("second import_all");
    assert_eq!(
        second_outcomes.len(),
        2,
        "second import should still enumerate both files"
    );
    assert!(second_outcomes.iter().all(|outcome| outcome.is_skipped()));
    assert!(
        second_outcomes
            .iter()
            .all(|outcome| outcome.changed_asset_ids().next().is_none())
    );
    let store_after = acacia_asset::ProjectImportStore::open(project_root).expect("open no-op store");
    assert_eq!(store_after.generation_sha256(), Some(&generation_before));
    assert_eq!(
        fs::read(store_after.head_path()).expect("read no-op HEAD"),
        head_bytes_before
    );

    // Complete actions must be unchanged.
    let entry_a_second = import_record(&service, "assets/data_a.txt");
    let entry_b_second = import_record(&service, "assets/data_b.txt");
    assert_eq!(
        entry_a_first.action, entry_a_second.action,
        "data_a action must not change when content is unchanged"
    );
    assert_eq!(
        entry_b_first.action, entry_b_second.action,
        "data_b action must not change when content is unchanged"
    );

    // --- Modify data_b only ---
    fs::write(&path_b, b"MODIFIED content of B").expect("modify data_b.txt");

    // stale_assets() must report exactly data_b as stale.
    let stale = service.stale_assets().expect("stale_assets after modify");
    assert_eq!(
        stale.len(),
        1,
        "exactly one asset should be stale after modifying data_b"
    );
    assert!(
        stale.contains(&id_b),
        "stale_assets should contain data_b's AssetId"
    );
    assert!(
        !stale.contains(&id_a),
        "stale_assets must not contain data_a's AssetId"
    );

    // --- Third import after modification ---
    let third_outcomes = service.import_all().expect("third import_all");
    assert_eq!(
        third_outcomes.len(),
        2,
        "third import should enumerate both files"
    );
    let outcome_a = third_outcomes
        .iter()
        .find(|outcome| outcome.asset_id == id_a)
        .expect("third outcome for data_a");
    let outcome_b = third_outcomes
        .iter()
        .find(|outcome| outcome.asset_id == id_b)
        .expect("third outcome for data_b");
    assert!(outcome_a.is_skipped(), "unchanged data_a must be skipped");
    assert!(outcome_b.executed, "modified data_b must execute");

    // data_a's action must be unchanged (it was not re-imported).
    let entry_a_third = import_record(&service, "assets/data_a.txt");
    assert_eq!(
        entry_a_first.action, entry_a_third.action,
        "data_a action must remain stable across the third import"
    );

    // data_b's action must differ (it was re-imported with new content).
    let entry_b_third = import_record(&service, "assets/data_b.txt");
    assert_ne!(
        entry_b_first.action, entry_b_third.action,
        "data_b action must change after the source file was modified"
    );

    // The artifact for data_b must now contain the new content.
    let imported_b = fs::read(resolved_output_path(&service, id_b)).expect("read data_b artifact");
    assert_eq!(
        imported_b, b"MODIFIED content of B",
        "artifact for data_b must reflect the new content"
    );

    // The artifact for data_a must still contain the original content.
    let imported_a = fs::read(&artifact_a).expect("read data_a artifact");
    assert_eq!(
        imported_a, b"content of A",
        "artifact for data_a must be unchanged"
    );

    // Cleanup.
    fs::remove_dir_all(&asset_dir).ok();
}

/// Verify that importing 3 files produces a populated registry and manifest,
/// and that both serialise/deserialise through TOML without data loss.
#[test]
fn import_all_creates_registry_and_manifest() {
    let asset_dir = make_temp_dir("assets");

    // Write three files with distinct extensions supported by CopyImporter.
    fs::write(asset_dir.join("alpha.txt"), b"alpha").expect("write alpha.txt");
    fs::write(asset_dir.join("beta.json"), b"{\"key\":\"value\"}").expect("write beta.json");
    fs::write(asset_dir.join("gamma.toml"), b"key = \"value\"").expect("write gamma.toml");

    let service = test_service(&asset_dir);
    let imported = service.import_all().expect("import_all");
    assert_eq!(imported.len(), 3, "all three files should be imported");

    // Registry must contain exactly 3 entries.
    assert_eq!(
        registry_snapshot(&service).all_entries().len(),
        3,
        "registry must have 3 entries"
    );

    // Every outcome must resolve through its target manifest record to one exact output.
    for outcome in &imported {
        let source_path = format!("assets/{}", outcome.source_path);
        let record = import_record(&service, &source_path);
        let output = primary_output(&record, outcome.asset_id);
        assert_eq!(record.action.importer().importer_id(), outcome.importer_id);
        let output_path = resolved_output_path(&service, outcome.asset_id);
        assert!(output_path.is_file());
        assert_eq!(
            output.object_sha256,
            hash_bytes(&fs::read(output_path).unwrap())
        );
    }

    // --- Serialise registry to TOML and round-trip ---
    let registry = registry_snapshot(&service);
    let registry_toml = registry.to_toml().expect("registry to_toml");

    let restored_registry =
        AssetRegistry::from_toml(&registry_toml).expect("registry from_toml round-trip");

    assert_eq!(
        restored_registry.all_entries().len(),
        3,
        "restored registry must still have 3 entries"
    );

    // Every original entry must survive the round-trip.
    for entry in registry.all_entries() {
        let restored = restored_registry
            .lookup(entry.id())
            .expect("original entry must be present in restored registry");
        assert_eq!(
            restored.path(),
            entry.path(),
            "restored path must match original for id {}",
            entry.id()
        );
    }

    // --- Serialise manifest to TOML and round-trip ---
    let manifest_toml = manifest_snapshot(&service)
        .to_toml()
        .expect("manifest to_toml");

    let restored_manifest =
        ImportManifest::from_toml(&manifest_toml).expect("manifest from_toml round-trip");

    for outcome in &imported {
        let source_path = format!("assets/{}", outcome.source_path);
        let original = import_record(&service, &source_path);
        let source_key = AssetKey::project(&source_path).expect("project source key");
        let restored = restored_manifest
            .get(&source_key)
            .expect("restored source record");
        assert_eq!(
            &original, restored,
            "complete record must survive round-trip for {}",
            outcome.asset_id
        );
    }

    // Cleanup.
    fs::remove_dir_all(&asset_dir).ok();
}

/// Test 1: Re-importing the same content produces the same action (content-addressed
/// identity). Because AssetIds are assigned by registry path on first import, a second
/// import of an unchanged file must produce the same manifest action.
#[test]
fn asset_id_stable_on_reimport_same_content() {
    let asset_dir = make_temp_dir("stable-id");

    let content = b"deterministic content for hash stability test";
    fs::write(asset_dir.join("stable.txt"), content).expect("write stable.txt");

    let service = test_service(&asset_dir);
    service.import_all().expect("first import");

    let id = registry_snapshot(&service)
        .lookup_by_path("assets/stable.txt")
        .expect("registry entry")
        .id();

    let action_first = import_record(&service, "assets/stable.txt").action;

    service.import_all().expect("second import");

    let action_second = import_record(&service, "assets/stable.txt").action;

    assert_eq!(
        action_first, action_second,
        "the complete action must be identical for unchanged content across multiple imports"
    );

    // The immutable object's digest tracks the source bytes exactly.
    let expected_hash = hash_bytes(content);
    let entry = import_record(&service, "assets/stable.txt");
    let output = primary_output(&entry, id);
    assert_eq!(
        output.object_sha256, expected_hash,
        "object digest must match hash_bytes of the raw source content"
    );

    fs::remove_dir_all(&asset_dir).ok();
}

#[cfg(all(feature = "acacia-rendering", feature = "acacia-terrain3d"))]
#[test]
fn settings_reimport_republishes_same_asset_identity_with_changed_output() {
    use acacia_asset::ImporterSettingValue;

    let asset_dir = make_temp_dir("terrain-settings-reimport");
    let project_root = asset_dir.parent().expect("project root");
    let source = asset_dir.join("height.png");
    let img: image::GrayImage =
        image::ImageBuffer::from_fn(5, 5, |x, y| image::Luma([((x + y * 5) % 256) as u8]));
    image::DynamicImage::ImageLuma8(img)
        .save(&source)
        .expect("write heightmap");

    let target = ImportTarget::standard("linux", ImportRole::Client).unwrap();
    let service = support::import_service(
        project_root,
        target.clone(),
        &["acacia-rendering", "acacia-terrain3d"],
    );

    let settings_with_size = |tile_world_size: f64| -> acacia_asset::ImporterSettings {
        let defaults = service
            .catalog_snapshot()
            .expect("worker catalog")
            .default_binding_for_source(Path::new("height.png"))
            .expect("image importer")
            .settings()
            .clone();
        let mut root = defaults.values().clone();
        root.insert(
            "asset_kind".to_string(),
            ImporterSettingValue::String("terrain".to_string()),
        );
        let terrain = root
            .get_mut("terrain")
            .and_then(ImporterSettingValue::as_table_mut)
            .expect("terrain settings table");
        terrain.insert("resolution".to_string(), ImporterSettingValue::Integer(5));
        terrain.insert(
            "tile_world_size".to_string(),
            ImporterSettingValue::Float(tile_world_size),
        );
        terrain.insert(
            "height_range".to_string(),
            ImporterSettingValue::Array(vec![
                ImporterSettingValue::Float(-10.0),
                ImporterSettingValue::Float(90.0),
            ]),
        );
        terrain.insert(
            "format".to_string(),
            ImporterSettingValue::String("r32_float".to_string()),
        );
        terrain.insert(
            "r32_height_range".to_string(),
            ImporterSettingValue::Array(vec![
                ImporterSettingValue::Float(-10.0),
                ImporterSettingValue::Float(90.0),
            ]),
        );
        terrain.insert(
            "tile_coordinates".to_string(),
            ImporterSettingValue::Array(vec![ImporterSettingValue::Integer(2), ImporterSettingValue::Integer(3)]),
        );
        terrain.insert("splatmaps".to_string(), ImporterSettingValue::Array(Vec::new()));
        terrain.insert("holes".to_string(), ImporterSettingValue::String(String::new()));
        terrain.insert("detail_density".to_string(), ImporterSettingValue::String(String::new()));
        terrain.insert("split".to_string(), ImporterSettingValue::Integer(1));
        acacia_asset::ImporterSettings::new(root).expect("valid terrain settings")
    };

    let mut tx = service.begin().expect("begin baseline terrain import");
    tx.configure_importer_settings(&source, settings_with_size(1.0))
        .expect("configure baseline terrain settings");
    let baseline = tx.import_file(&source).expect("import baseline terrain");
    tx.commit().expect("commit baseline terrain");
    assert!(baseline.executed);
    assert!(service.stale_assets().expect("stale set").is_empty());

    let baseline_record = import_record(&service, "assets/height.png");
    let baseline_output = primary_output(&baseline_record, baseline.asset_id).clone();
    let baseline_bytes = fs::read(resolved_output_path(&service, baseline.asset_id)).expect("read baseline tile");

    let configured_id = service
        .configure_importer_settings(&source, settings_with_size(8.0))
        .expect("configure changed tile_world_size");
    assert_eq!(configured_id, baseline.asset_id);
    assert_eq!(service.stale_assets().expect("stale set"), vec![baseline.asset_id]);

    let outcomes = service.import_all().expect("reimport with updated settings");
    let [reimported] = outcomes.as_slice() else {
        panic!("expected single terrain outcome, got {}", outcomes.len());
    };
    assert!(reimported.executed);
    assert_eq!(reimported.asset_id, baseline.asset_id);
    assert!(service.stale_assets().expect("post-reimport stale set").is_empty());

    let updated_record = import_record(&service, "assets/height.png");
    let updated_output = primary_output(&updated_record, baseline.asset_id).clone();
    let updated_bytes = fs::read(resolved_output_path(&service, baseline.asset_id)).expect("read updated tile");
    let updated_size = updated_record
        .action
        .settings()
        .get("terrain")
        .and_then(ImporterSettingValue::as_table)
        .and_then(|terrain| terrain.get("tile_world_size"))
        .and_then(ImporterSettingValue::as_float)
        .expect("updated tile_world_size");

    assert_eq!(updated_size.to_bits(), 8.0_f64.to_bits());
    assert_ne!(updated_record.action.sha256(), baseline_record.action.sha256());
    assert_ne!(updated_output.object_sha256, baseline_output.object_sha256);
    assert_ne!(updated_bytes, baseline_bytes);
}
