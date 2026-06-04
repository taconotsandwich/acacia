use std::fs;
use std::path::PathBuf;

use acacia_asset::{hash_bytes, AssetRegistry, ImportManifest};
use acacia_core::AssetId;
use acacia_import::{CopyImporter, ImportPipeline};

// Generate a unique temp directory path using a random AssetId.
fn make_temp_dir(label: &str) -> PathBuf {
    let id = AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-integ-{}-{}", label, id));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// Phase gate verification: place files, import, verify cache outputs and manifest;
/// modify one file, re-import, verify only the changed file's manifest hash updated.
///
/// `import_all` returns all asset IDs it processed (it does not filter to only
/// newly-imported ones). Staleness detection is performed via `stale_assets()`
/// and by comparing manifest hashes before and after the second import.
#[test]
fn import_modify_reimport_only_changed() {
    let asset_dir = make_temp_dir("assets");
    let cache_dir = make_temp_dir("cache");

    // Write two source files.
    let path_a = asset_dir.join("data_a.txt");
    let path_b = asset_dir.join("data_b.txt");
    fs::write(&path_a, b"content of A").expect("write data_a.txt");
    fs::write(&path_b, b"content of B").expect("write data_b.txt");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline.register_importer(CopyImporter);

    // --- First import ---
    let first_ids = pipeline.import_all().expect("first import_all");
    assert_eq!(first_ids.len(), 2, "first import should process both files");

    // Identify which AssetId belongs to which file via the registry.
    let id_a = pipeline
        .registry()
        .lookup_by_path("data_a.txt")
        .expect("registry entry for data_a.txt")
        .id;
    let id_b = pipeline
        .registry()
        .lookup_by_path("data_b.txt")
        .expect("registry entry for data_b.txt")
        .id;

    // Both cache files must exist.
    let cache_a = cache_dir.join("desktop").join(format!("{}.bin", id_a));
    let cache_b = cache_dir.join("desktop").join(format!("{}.bin", id_b));
    assert!(cache_a.exists(), "cache file for data_a.txt should exist");
    assert!(cache_b.exists(), "cache file for data_b.txt should exist");

    // Manifest must have entries for both assets.
    let entry_a_first = pipeline
        .manifest()
        .get(id_a)
        .expect("manifest entry for data_a.txt after first import")
        .clone();
    let entry_b_first = pipeline
        .manifest()
        .get(id_b)
        .expect("manifest entry for data_b.txt after first import")
        .clone();

    // --- Second import with no changes ---
    // stale_assets() should report nothing stale.
    let stale_before_modify = pipeline.stale_assets().expect("stale_assets before modify");
    assert!(
        stale_before_modify.is_empty(),
        "no assets should be stale immediately after a fresh import"
    );

    // import_all still returns all IDs (it processes every matching file).
    let second_ids = pipeline.import_all().expect("second import_all");
    assert_eq!(
        second_ids.len(),
        2,
        "second import should still enumerate both files"
    );

    // Manifest hashes must be unchanged.
    let entry_a_second = pipeline
        .manifest()
        .get(id_a)
        .expect("manifest entry for data_a.txt after second import")
        .clone();
    let entry_b_second = pipeline
        .manifest()
        .get(id_b)
        .expect("manifest entry for data_b.txt after second import")
        .clone();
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
    let third_ids = pipeline.import_all().expect("third import_all");
    assert_eq!(
        third_ids.len(),
        2,
        "third import should enumerate both files"
    );

    // data_a's source hash must be unchanged (it was not re-imported).
    let entry_a_third = pipeline
        .manifest()
        .get(id_a)
        .expect("manifest entry for data_a.txt after third import")
        .clone();
    assert_eq!(
        entry_a_first.input_fingerprint, entry_a_third.input_fingerprint,
        "data_a fingerprint must remain stable across the third import"
    );

    // data_b's source hash must differ (it was re-imported with new content).
    let entry_b_third = pipeline
        .manifest()
        .get(id_b)
        .expect("manifest entry for data_b.txt after third import")
        .clone();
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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline.register_importer(CopyImporter);

    let imported = pipeline.import_all().expect("import_all");
    assert_eq!(imported.len(), 3, "all three files should be imported");

    // Registry must contain exactly 3 entries.
    assert_eq!(
        pipeline.registry().all_entries().len(),
        3,
        "registry must have 3 entries"
    );

    // Manifest must have an entry for each imported AssetId.
    for &id in &imported {
        assert!(
            pipeline.manifest().get(id).is_some(),
            "manifest must have an entry for every imported AssetId"
        );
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
            .lookup(entry.id)
            .expect("original entry must be present in restored registry");
        assert_eq!(
            restored.path, entry.path,
            "restored path must match original for id {}",
            entry.id
        );
    }

    // --- Serialise manifest to TOML and round-trip ---
    let manifest_toml = pipeline.manifest().to_toml().expect("manifest to_toml");

    let restored_manifest =
        ImportManifest::from_toml(&manifest_toml).expect("manifest from_toml round-trip");

    for &id in &imported {
        let original = pipeline
            .manifest()
            .get(id)
            .expect("original manifest entry");
        let restored = restored_manifest.get(id).expect("restored manifest entry");

        assert_eq!(
            original.input_fingerprint, restored.input_fingerprint,
            "input_fingerprint must survive round-trip for id {}",
            id
        );
        assert_eq!(
            original.output_hash, restored.output_hash,
            "output_hash must survive round-trip for id {}",
            id
        );
        assert_eq!(
            original.dependencies, restored.dependencies,
            "dependencies must survive round-trip for id {}",
            id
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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline.register_importer(CopyImporter);

    let imported = pipeline.import_all().expect("import font/cursor assets");
    assert_eq!(imported.len(), files.len());

    for (name, bytes) in files {
        let entry = pipeline
            .registry()
            .lookup_by_path(name)
            .unwrap_or_else(|| panic!("registry entry for {name}"));
        assert_eq!(entry.type_name.as_deref(), Some("BinaryAsset"));

        let cache_file = cache_dir.join("desktop").join(format!("{}.bin", entry.id));
        assert_eq!(
            fs::read(cache_file).unwrap_or_else(|_| panic!("read cache file for {name}")),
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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline.register_importer(CopyImporter);

    pipeline.import_all().expect("first import");

    let id = pipeline
        .registry()
        .lookup_by_path("stable.txt")
        .expect("registry entry")
        .id;

    let hash_first = pipeline
        .manifest()
        .get(id)
        .expect("manifest entry first")
        .input_fingerprint
        .clone();

    pipeline.import_all().expect("second import");

    let hash_second = pipeline
        .manifest()
        .get(id)
        .expect("manifest entry second")
        .input_fingerprint
        .clone();

    assert_eq!(
        hash_first, hash_second,
        "input fingerprint must be identical for unchanged content across multiple imports"
    );

    // The output hash is still a raw content hash; assert that it tracks the
    // source bytes exactly.
    let expected_hash = hash_bytes(content);
    let entry = pipeline.manifest().get(id).expect("entry");
    assert_eq!(
        entry.output_hash, expected_hash,
        "output hash must match hash_bytes of the raw source content"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Test 2: After importing a file and then deleting it, stale_assets() returns an error
/// because it cannot hash the now-missing source file. This verifies that stale detection
/// correctly surfaces I/O failures for deleted assets.
#[test]
fn handle_invalidation_on_delete_causes_stale_error() {
    let asset_dir = make_temp_dir("invalidate");
    let cache_dir = make_temp_dir("invalidate-cache");

    let source = asset_dir.join("transient.txt");
    fs::write(&source, b"content to delete").expect("write transient.txt");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline.register_importer(CopyImporter);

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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline.register_importer(CopyImporter);

    let imported = pipeline.import_all().expect("import_all");
    assert_eq!(imported.len(), 1, "one file should be imported");

    let id = imported[0];

    // Step 1 keys the cache directory by platform profile.
    let cache_file = cache_dir.join("desktop").join(format!("{}.bin", id));
    assert!(cache_file.exists(), "cache file must exist after import");

    let cached_content = fs::read(&cache_file).expect("read cache file");
    assert_eq!(cached_content, content, "cached content must match source");

    let entry = pipeline.manifest().get(id).expect("manifest entry");

    let expected_hash = hash_bytes(content);
    assert_eq!(
        entry.output_hash, expected_hash,
        "manifest output_hash must equal hash_bytes of copied content"
    );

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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline.register_importer(CopyImporter);

    pipeline.import_all().expect("import_all");

    let id_a = pipeline
        .registry()
        .lookup_by_path("a.txt")
        .expect("registry entry for a.txt")
        .id;

    let id_b = pipeline
        .registry()
        .lookup_by_path("b.txt")
        .expect("registry entry for b.txt")
        .id;

    assert_ne!(
        id_a, id_b,
        "two distinct paths must produce distinct AssetIds even with identical content"
    );

    assert_eq!(
        pipeline.registry().lookup(id_a).expect("lookup id_a").path,
        "a.txt"
    );
    assert_eq!(
        pipeline.registry().lookup(id_b).expect("lookup id_b").path,
        "b.txt"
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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline.register_importer(CopyImporter);

    pipeline.import_all().expect("import_all");

    let manifest_toml = pipeline.manifest().to_toml().expect("manifest to_toml");

    let id_mesh = pipeline
        .registry()
        .lookup_by_path("mesh.txt")
        .expect("mesh registry entry")
        .id;
    let id_texture = pipeline
        .registry()
        .lookup_by_path("texture.json")
        .expect("texture registry entry")
        .id;

    let mut id_pairs = vec![
        (id_mesh.to_string(), "00000000-0000-0000-0000-000000000001"),
        (
            id_texture.to_string(),
            "00000000-0000-0000-0000-000000000002",
        ),
    ];
    id_pairs.sort_by(|a, b| a.0.cmp(&b.0));

    let mut stabilized = manifest_toml;
    for (real_id, placeholder) in &id_pairs {
        stabilized = stabilized.replace(real_id.as_str(), placeholder);
    }
    // Redact the composite input fingerprint — it depends on the importer
    // version and the platform-profile fingerprint, both of which we don't
    // want to bake into the snapshot.
    let stabilized = redact_fingerprint(&stabilized);

    let mut entry_blocks: Vec<String> = stabilized
        .trim()
        .split("[[entries]]")
        .filter(|s| !s.trim().is_empty())
        .map(|block| format!("[[entries]]\n{}", block.trim()))
        .collect();
    entry_blocks.sort();
    let sorted_manifest = entry_blocks.join("\n");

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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline.register_importer(CopyImporter);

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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline.register_importer(CopyImporter);

    let imported = pipeline.import_all().expect("import large file");
    assert_eq!(imported.len(), 1, "one file must be imported");

    let id = imported[0];
    let cache_file = cache_dir.join("desktop").join(format!("{}.bin", id));
    assert!(cache_file.exists(), "cache file for large asset must exist");

    let cached = fs::read(&cache_file).expect("read large cache file");
    assert_eq!(cached.len(), 1024 * 1024, "cached file must be 1 MB");

    let entry = pipeline.manifest().get(id).expect("manifest entry");
    let expected_hash = hash_bytes(&large_content);
    assert_eq!(
        entry.output_hash, expected_hash,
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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline.register_importer(CopyImporter);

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

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline.register_importer(CopyImporter);

    pipeline.import_all().expect("initial import");

    let id_deleted = pipeline
        .registry()
        .lookup_by_path("delete_me.txt")
        .expect("registry entry for delete_me.txt")
        .id;

    assert!(
        pipeline.manifest().get(id_deleted).is_some(),
        "manifest must have an entry for the file before deletion"
    );

    fs::remove_file(asset_dir.join("delete_me.txt")).expect("delete source");

    assert!(
        pipeline.manifest().get(id_deleted).is_some(),
        "manifest must still contain the entry for the deleted file (no automatic cleanup)"
    );

    let fresh_manifest = ImportManifest::new();
    assert!(
        fresh_manifest.needs_reimport(id_deleted, "desktop", "anyhash"),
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
