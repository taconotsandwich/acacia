/// Test 2: After importing a file and then deleting it, stale_assets() returns an error
/// because it cannot hash the now-missing source file. This verifies that stale detection
/// correctly surfaces I/O failures for deleted assets.
#[test]
fn handle_invalidation_on_delete_causes_stale_error() {
    let asset_dir = make_temp_dir("invalidate");
    let cache_dir = make_temp_dir("invalidate-cache");

    let source = asset_dir.join("transient.txt");
    fs::write(&source, b"content to delete").expect("write transient.txt");

    let mut pipeline = test_pipeline(&asset_dir, &cache_dir);
    pipeline
        .register_importer(CopyImporter)
        .expect("register copy importer");

    pipeline.import_all().expect("import");

    fs::remove_file(&source).expect("delete source");

    let stale_result = pipeline.stale_assets();
    assert!(
        stale_result.is_err(),
        "stale_assets must return Err when a registered source file is missing"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Test 3: Import a file, verify the cache output file exists and its content hash
/// recorded in the manifest matches what hash_bytes produces for the source content.
#[test]
fn import_pipeline_verify_cache() {
    let asset_dir = make_temp_dir("verify-cache");
    let cache_dir = make_temp_dir("verify-cache-out");

    let content = b"cache verification payload";
    fs::write(asset_dir.join("payload.txt"), content).expect("write payload.txt");

    let mut pipeline = test_pipeline(&asset_dir, &cache_dir);
    pipeline
        .register_importer(CopyImporter)
        .expect("register copy importer");

    let imported = pipeline.import_all().expect("import_all");
    assert_eq!(imported.len(), 1, "one file should be imported");

    let id = imported[0].asset_id;
    let entry = import_record(&pipeline, "assets/payload.txt");
    let output = primary_output(entry, id);
    let cache_file = PathBuf::from(&output.output_path);
    assert!(cache_file.exists(), "cache file must exist after import");

    let cached_content = fs::read(&cache_file).expect("read cache file");
    assert_eq!(cached_content, content, "cached content must match source");

    let expected_hash = hash_bytes(content);
    assert_eq!(
        output.output_hash, expected_hash,
        "manifest output_hash must equal hash_bytes of copied content"
    );
    assert!(output.dependencies.is_empty());

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Test 4: Import "a.txt" and "b.txt" with the same content; verify each path gets
/// a distinct AssetId and registry lookup works for both. This simulates registry
/// behavior when tracking files before and after a rename.
#[test]
fn rename_source_tracking_distinct_ids_per_path() {
    let asset_dir = make_temp_dir("rename-src");
    let cache_dir = make_temp_dir("rename-cache");

    let content = b"shared content";
    fs::write(asset_dir.join("a.txt"), content).expect("write a.txt");
    fs::write(asset_dir.join("b.txt"), content).expect("write b.txt");

    let mut pipeline = test_pipeline(&asset_dir, &cache_dir);
    pipeline
        .register_importer(CopyImporter)
        .expect("register copy importer");

    pipeline.import_all().expect("import_all");

    let id_a = pipeline
        .registry()
        .lookup_by_path("assets/a.txt")
        .expect("registry entry for a.txt")
        .id();

    let id_b = pipeline
        .registry()
        .lookup_by_path("assets/b.txt")
        .expect("registry entry for b.txt")
        .id();

    assert_ne!(
        id_a, id_b,
        "two distinct paths must produce distinct AssetIds even with identical content"
    );

    assert_eq!(
        pipeline
            .registry()
            .lookup(id_a)
            .expect("lookup id_a")
            .path(),
        "assets/a.txt"
    );
    assert_eq!(
        pipeline
            .registry()
            .lookup(id_b)
            .expect("lookup id_b")
            .path(),
        "assets/b.txt"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Test 5: Import 2 files, serialize the manifest to TOML, replace UUID strings
/// with deterministic placeholders, and snapshot the stabilized result. This gives
/// a stable snapshot of the manifest structure regardless of random UUIDs.
#[test]
fn import_manifest_snapshot() {
    let asset_dir = make_temp_dir("manifest-snap");
    let cache_dir = make_temp_dir("manifest-snap-cache");

    fs::write(asset_dir.join("mesh.txt"), b"mesh data").expect("write mesh.txt");
    fs::write(asset_dir.join("texture.json"), b"{\"w\":256,\"h\":256}")
        .expect("write texture.json");

    let mut pipeline = test_pipeline(&asset_dir, &cache_dir);
    pipeline
        .register_importer(CopyImporter)
        .expect("register copy importer");

    pipeline.import_all().expect("import_all");

    let manifest_toml = pipeline.manifest().to_toml().expect("manifest to_toml");

    let id_mesh = pipeline
        .registry()
        .lookup_by_path("assets/mesh.txt")
        .expect("mesh registry entry")
        .id();
    let id_texture = pipeline
        .registry()
        .lookup_by_path("assets/texture.json")
        .expect("texture registry entry")
        .id();

    let mut id_pairs = vec![
        (id_mesh.to_string(), "00000000-0000-0000-0000-000000000001"),
        (
            id_texture.to_string(),
            "00000000-0000-0000-0000-000000000002",
        ),
    ];
    id_pairs.sort_by(|a, b| a.0.cmp(&b.0));

    let mut stabilized = manifest_toml
        .replace(asset_dir.to_string_lossy().as_ref(), "<asset-dir>")
        .replace(cache_dir.to_string_lossy().as_ref(), "<cache-dir>");
    for (real_id, placeholder) in &id_pairs {
        stabilized = stabilized.replace(real_id.as_str(), placeholder);
    }
    // Redact the composite input fingerprint — it depends on the importer
    // version and the platform-profile fingerprint, both of which we don't
    // want to bake into the snapshot.
    let stabilized = redact_fingerprint(&stabilized);

    let mut manifest_parts = stabilized.trim().split("[[records]]");
    let header = manifest_parts.next().unwrap_or_default().trim();
    let mut entry_blocks: Vec<String> = manifest_parts
        .filter(|s| !s.trim().is_empty())
        .map(|block| format!("[[records]]\n{}", block.trim()))
        .collect();
    entry_blocks.sort();
    let sorted_manifest = format!("{header}\n\n{}", entry_blocks.join("\n"));

    insta::assert_snapshot!("import_manifest_two_files", sorted_manifest);

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Test 6: A file with an unsupported extension causes import_file to return Err
/// because no registered importer handles it. CopyImporter handles txt/json/toml/yaml
/// only; .glb has no handler.
#[test]
fn corrupt_file_import_error() {
    let asset_dir = make_temp_dir("corrupt");
    let cache_dir = make_temp_dir("corrupt-cache");

    let garbage = vec![0xFFu8, 0xFEu8, 0xFDu8, 0x00u8, 0x01u8];
    let corrupt_path = asset_dir.join("corrupt.glb");
    fs::write(&corrupt_path, &garbage).expect("write corrupt.glb");

    let mut pipeline = test_pipeline(&asset_dir, &cache_dir);
    pipeline
        .register_importer(CopyImporter)
        .expect("register copy importer");

    let result = pipeline.import_file(&corrupt_path);
    assert!(
        result.is_err(),
        "import of a file with unsupported extension must return Err"
    );
    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("no importer") || err_msg.contains("glb"),
        "error message should mention the missing importer or extension, got: {}",
        err_msg
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Test 7: Import a 1 MB file; verify no crash, cache file exists with the correct
/// byte length, and manifest records the right hash.
#[test]
fn large_file_import_succeeds() {
    let asset_dir = make_temp_dir("large");
    let cache_dir = make_temp_dir("large-cache");

    let large_content: Vec<u8> = (0u8..=255).cycle().take(1024 * 1024).collect();
    fs::write(asset_dir.join("large.txt"), &large_content).expect("write large.txt");

    let mut pipeline = test_pipeline(&asset_dir, &cache_dir);
    pipeline
        .register_importer(CopyImporter)
        .expect("register copy importer");

    let imported = pipeline.import_all().expect("import large file");
    assert_eq!(imported.len(), 1, "one file must be imported");

    let id = imported[0].asset_id;
    let entry = import_record(&pipeline, "assets/large.txt");
    let output = primary_output(entry, id);
    let cache_file = PathBuf::from(&output.output_path);
    assert!(cache_file.exists(), "cache file for large asset must exist");

    let cached = fs::read(&cache_file).expect("read large cache file");
    assert_eq!(cached.len(), 1024 * 1024, "cached file must be 1 MB");

    let expected_hash = hash_bytes(&large_content);
    assert_eq!(
        output.output_hash, expected_hash,
        "manifest output hash must be correct for large file"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Test 8: After importing a file and deleting the source, stale_assets() must return
/// Err rather than silently ignoring the missing file. This confirms I/O errors are
/// propagated from stale detection.
#[test]
fn delete_source_stale_detection() {
    let asset_dir = make_temp_dir("stale-detect");
    let cache_dir = make_temp_dir("stale-detect-cache");

    let source = asset_dir.join("item.txt");
    fs::write(&source, b"some content").expect("write item.txt");

    let mut pipeline = test_pipeline(&asset_dir, &cache_dir);
    pipeline
        .register_importer(CopyImporter)
        .expect("register copy importer");

    pipeline.import_all().expect("import");

    let stale_before = pipeline.stale_assets().expect("stale before delete");
    assert!(
        stale_before.is_empty(),
        "nothing should be stale right after import"
    );

    fs::remove_file(&source).expect("delete source");

    let stale_result = pipeline.stale_assets();
    assert!(
        stale_result.is_err(),
        "stale_assets must return Err when a registered asset file is missing on disk"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Test 9: Import two files, delete one source, verify the manifest retains the entry
/// for the deleted file (no automatic cleanup). A fresh manifest (representing a
/// re-initialized session without prior data) reports the deleted asset as needing
/// reimport.
#[test]
fn delete_source_manifest_cleanup() {
    let asset_dir = make_temp_dir("manifest-cleanup");
    let cache_dir = make_temp_dir("manifest-cleanup-cache");

    fs::write(asset_dir.join("keep.txt"), b"keep this").expect("write keep.txt");
    fs::write(asset_dir.join("delete_me.txt"), b"delete this").expect("write delete_me.txt");

    let mut pipeline = test_pipeline(&asset_dir, &cache_dir);
    pipeline
        .register_importer(CopyImporter)
        .expect("register copy importer");

    pipeline.import_all().expect("initial import");

    let id_deleted = pipeline
        .registry()
        .lookup_by_path("assets/delete_me.txt")
        .expect("registry entry for delete_me.txt")
        .id();
    let deleted_output = primary_output(
        import_record(&pipeline, "assets/delete_me.txt"),
        id_deleted,
    );
    assert!(PathBuf::from(&deleted_output.output_path).is_file());
    let target_key = pipeline.target().cache_key();

    assert!(
        pipeline
            .manifest()
            .get_for_profile("assets/delete_me.txt", &target_key)
            .is_some(),
        "manifest must have an entry for the file before deletion"
    );

    fs::remove_file(asset_dir.join("delete_me.txt")).expect("delete source");

    assert!(
        pipeline
            .manifest()
            .get_for_profile("assets/delete_me.txt", &target_key)
            .is_some(),
        "manifest must still contain the entry for the deleted file (no automatic cleanup)"
    );

    let fresh_manifest = ImportManifest::new();
    assert!(
        fresh_manifest.needs_reimport(
            "assets/delete_me.txt",
            &target_key,
            "copy",
            "v1",
            "anyhash"
        ),
        "a fresh manifest must indicate the deleted asset needs reimport"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Replace `input_fingerprint = "..."` values in TOML with a stable
/// placeholder so the snapshot is independent of the importer-version /
/// profile-hash contribution to the composite fingerprint.
fn redact_fingerprint(toml: &str) -> String {
    let mut out = String::with_capacity(toml.len());
    for line in toml.lines() {
        if line.starts_with("input_fingerprint = ") {
            out.push_str("input_fingerprint = \"<redacted>\"");
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}
