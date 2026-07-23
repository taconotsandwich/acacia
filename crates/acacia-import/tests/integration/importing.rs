/// Phase gate verification: place files, import, verify cache outputs and manifest;
/// modify one file, re-import, verify only the changed file's manifest hash updated.
///
/// `import_all` returns an outcome for every source it processed. Staleness
/// detection is performed via `stale_assets()` and by comparing the strict
/// source/profile records before and after the second import.
#[test]
fn import_modify_reimport_only_changed() {
    let asset_dir = make_temp_dir("assets");
    let cache_dir = make_temp_dir("cache");

    // Write two source files.
    let path_a = asset_dir.join("data_a.txt");
    let path_b = asset_dir.join("data_b.txt");
    fs::write(&path_a, b"content of A").expect("write data_a.txt");
    fs::write(&path_b, b"content of B").expect("write data_b.txt");

    let mut pipeline = test_pipeline(&asset_dir, &cache_dir);
    pipeline
        .register_importer(CopyImporter)
        .expect("register copy importer");

    // --- First import ---
    let first_outcomes = pipeline.import_all().expect("first import_all");
    assert_eq!(
        first_outcomes.len(),
        2,
        "first import should process both files"
    );
    assert!(first_outcomes.iter().all(|outcome| outcome.executed));

    // Identify which AssetId belongs to which file via the registry.
    let id_a = pipeline
        .registry()
        .lookup_by_path("assets/data_a.txt")
        .expect("registry entry for data_a.txt")
        .id();
    let id_b = pipeline
        .registry()
        .lookup_by_path("assets/data_b.txt")
        .expect("registry entry for data_b.txt")
        .id();

    let entry_a_first = import_record(&pipeline, "assets/data_a.txt").clone();
    let entry_b_first = import_record(&pipeline, "assets/data_b.txt").clone();

    // Exact cache paths come from the manifest outputs, not from a filename convention.
    let cache_a = PathBuf::from(&primary_output(&entry_a_first, id_a).output_path);
    let cache_b = PathBuf::from(&primary_output(&entry_b_first, id_b).output_path);
    assert!(cache_a.exists(), "cache file for data_a.txt should exist");
    assert!(cache_b.exists(), "cache file for data_b.txt should exist");
    assert_eq!(primary_output(&entry_a_first, id_a).dependencies, Vec::new());
    assert_eq!(primary_output(&entry_b_first, id_b).dependencies, Vec::new());

    // --- Second import with no changes ---
    // stale_assets() should report nothing stale.
    let stale_before_modify = pipeline.stale_assets().expect("stale_assets before modify");
    assert!(
        stale_before_modify.is_empty(),
        "no assets should be stale immediately after a fresh import"
    );

    // import_all still returns every source, while outcomes identify cache hits.
    let second_outcomes = pipeline.import_all().expect("second import_all");
    assert_eq!(
        second_outcomes.len(),
        2,
        "second import should still enumerate both files"
    );
    assert!(second_outcomes.iter().all(|outcome| outcome.is_skipped()));

    // Manifest hashes must be unchanged.
    let entry_a_second = import_record(&pipeline, "assets/data_a.txt").clone();
    let entry_b_second = import_record(&pipeline, "assets/data_b.txt").clone();
    assert_eq!(
        entry_a_first.input_fingerprint, entry_a_second.input_fingerprint,
        "data_a input fingerprint must not change when content is unchanged"
    );
    assert_eq!(
        entry_b_first.input_fingerprint, entry_b_second.input_fingerprint,
        "data_b input fingerprint must not change when content is unchanged"
    );

    // --- Modify data_b only ---
    fs::write(&path_b, b"MODIFIED content of B").expect("modify data_b.txt");

    // stale_assets() must report exactly data_b as stale.
    let stale = pipeline.stale_assets().expect("stale_assets after modify");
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
    let third_outcomes = pipeline.import_all().expect("third import_all");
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

    // data_a's source hash must be unchanged (it was not re-imported).
    let entry_a_third = import_record(&pipeline, "assets/data_a.txt").clone();
    assert_eq!(
        entry_a_first.input_fingerprint, entry_a_third.input_fingerprint,
        "data_a fingerprint must remain stable across the third import"
    );

    // data_b's source hash must differ (it was re-imported with new content).
    let entry_b_third = import_record(&pipeline, "assets/data_b.txt").clone();
    assert_ne!(
        entry_b_first.input_fingerprint, entry_b_third.input_fingerprint,
        "data_b fingerprint must change after the source file was modified"
    );

    // The cache file for data_b must now contain the new content.
    let cached_b = fs::read(&cache_b).expect("read data_b cache file");
    assert_eq!(
        cached_b, b"MODIFIED content of B",
        "cache file for data_b must reflect the new content"
    );

    // The cache file for data_a must still contain the original content.
    let cached_a = fs::read(&cache_a).expect("read data_a cache file");
    assert_eq!(
        cached_a, b"content of A",
        "cache file for data_a must be unchanged"
    );

    // Cleanup.
    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Verify that importing 3 files produces a populated registry and manifest,
/// and that both serialise/deserialise through TOML without data loss.
#[test]
fn import_all_creates_registry_and_manifest() {
    let asset_dir = make_temp_dir("assets");
    let cache_dir = make_temp_dir("cache");

    // Write three files with distinct extensions supported by CopyImporter.
    fs::write(asset_dir.join("alpha.txt"), b"alpha").expect("write alpha.txt");
    fs::write(asset_dir.join("beta.json"), b"{\"key\":\"value\"}").expect("write beta.json");
    fs::write(asset_dir.join("gamma.toml"), b"key = \"value\"").expect("write gamma.toml");

    let mut pipeline = test_pipeline(&asset_dir, &cache_dir);
    pipeline
        .register_importer(CopyImporter)
        .expect("register copy importer");

    let imported = pipeline.import_all().expect("import_all");
    assert_eq!(imported.len(), 3, "all three files should be imported");

    // Registry must contain exactly 3 entries.
    assert_eq!(
        pipeline.registry().all_entries().len(),
        3,
        "registry must have 3 entries"
    );

    // Every outcome must resolve through its source/profile record to one exact output.
    for outcome in &imported {
        let source_path = format!("assets/{}", outcome.source_path);
        let record = import_record(&pipeline, &source_path);
        let output = primary_output(record, outcome.asset_id);
        assert_eq!(record.importer_id, outcome.importer_id);
        assert!(PathBuf::from(&output.output_path).is_file());
        assert_eq!(output.output_hash, hash_bytes(&fs::read(&output.output_path).unwrap()));
    }

    // --- Serialise registry to TOML and round-trip ---
    let registry_toml = pipeline.registry().to_toml().expect("registry to_toml");

    let restored_registry =
        AssetRegistry::from_toml(&registry_toml).expect("registry from_toml round-trip");

    assert_eq!(
        restored_registry.all_entries().len(),
        3,
        "restored registry must still have 3 entries"
    );

    // Every original entry must survive the round-trip.
    for entry in pipeline.registry().all_entries() {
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
    let manifest_toml = pipeline.manifest().to_toml().expect("manifest to_toml");

    let restored_manifest =
        ImportManifest::from_toml(&manifest_toml).expect("manifest from_toml round-trip");
    let target_key = pipeline.target().cache_key();

    for outcome in &imported {
        let source_path = format!("assets/{}", outcome.source_path);
        let original = import_record(&pipeline, &source_path);
        let restored = restored_manifest
            .get_for_profile(&source_path, &target_key)
            .expect("restored source/target record");
        assert_eq!(
            original, restored,
            "complete record must survive round-trip for {}",
            outcome.asset_id
        );
    }

    // Cleanup.
    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn copy_importer_imports_font_and_cursor_binary_assets() {
    let asset_dir = make_temp_dir("assets");
    let cache_dir = make_temp_dir("cache");

    let files = [
        ("empty.cur", b"cursor-bytes".as_slice()),
        ("font.eot", b"eot-bytes".as_slice()),
        ("font.otf", b"otf-bytes".as_slice()),
        ("font.svg", b"<svg></svg>".as_slice()),
        ("font.ttf", b"ttf-bytes".as_slice()),
        ("font.woff", b"woff-bytes".as_slice()),
        ("font.woff2", b"woff2-bytes".as_slice()),
    ];

    for (name, bytes) in files {
        fs::write(asset_dir.join(name), bytes).expect("write binary source");
    }

    let mut pipeline = test_pipeline(&asset_dir, &cache_dir);
    pipeline
        .register_importer(CopyImporter)
        .expect("register copy importer");

    let imported = pipeline.import_all().expect("import font/cursor assets");
    assert_eq!(imported.len(), files.len());

    for (name, bytes) in files {
        let entry = pipeline
            .registry()
            .lookup_by_path(&format!("assets/{name}"))
            .unwrap_or_else(|| panic!("registry entry for {name}"));
        assert_eq!(entry.type_name(), "BinaryAsset");

        let record = import_record(&pipeline, &format!("assets/{name}"));
        let output = primary_output(record, entry.id());
        assert_eq!(output.type_name, "BinaryAsset");
        assert!(output.dependencies.is_empty());
        assert_eq!(
            fs::read(&output.output_path)
                .unwrap_or_else(|_| panic!("read recorded output for {name}")),
            bytes
        );
    }

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Test 1: Re-importing the same content produces the same source hash (content-addressed
/// identity). Because AssetIds are assigned by registry path on first import, a second
/// import of an unchanged file must produce the same manifest source_hash.
#[test]
fn asset_id_stable_on_reimport_same_content() {
    let asset_dir = make_temp_dir("stable-id");
    let cache_dir = make_temp_dir("stable-cache");

    let content = b"deterministic content for hash stability test";
    fs::write(asset_dir.join("stable.txt"), content).expect("write stable.txt");

    let mut pipeline = test_pipeline(&asset_dir, &cache_dir);
    pipeline
        .register_importer(CopyImporter)
        .expect("register copy importer");

    pipeline.import_all().expect("first import");

    let id = pipeline
        .registry()
        .lookup_by_path("assets/stable.txt")
        .expect("registry entry")
        .id();

    let hash_first = import_record(&pipeline, "assets/stable.txt")
        .input_fingerprint
        .clone();

    pipeline.import_all().expect("second import");

    let hash_second = import_record(&pipeline, "assets/stable.txt")
        .input_fingerprint
        .clone();

    assert_eq!(
        hash_first, hash_second,
        "input fingerprint must be identical for unchanged content across multiple imports"
    );

    // The output hash is still a raw content hash; assert that it tracks the
    // source bytes exactly.
    let expected_hash = hash_bytes(content);
    let entry = import_record(&pipeline, "assets/stable.txt");
    let output = primary_output(entry, id);
    assert_eq!(
        output.output_hash, expected_hash,
        "output hash must match hash_bytes of the raw source content"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
