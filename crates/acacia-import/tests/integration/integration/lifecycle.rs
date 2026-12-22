#[test]
fn stale_query_leaves_missing_sources_to_lifecycle_classification() {
    let asset_dir = make_temp_dir("invalidate");

    let source = asset_dir.join("transient.txt");
    fs::write(&source, b"content to delete").expect("write transient.txt");

    let service = test_service(&asset_dir);
    service.import_all().expect("import");

    fs::remove_file(&source).expect("delete source");

    assert!(service.stale_assets().expect("query stale assets").is_empty());

    fs::remove_dir_all(&asset_dir).ok();
}

/// Test 3: Import a file, verify its artifact exists and its content hash
/// recorded in the manifest matches what hash_bytes produces for the source content.
#[test]
fn project_service_verifies_imported_artifact() {
    let asset_dir = make_temp_dir("verify-artifact");

    let content = b"artifact verification payload";
    fs::write(asset_dir.join("payload.txt"), content).expect("write payload.txt");

    let service = test_service(&asset_dir);
    let imported = service.import_all().expect("import_all");
    assert_eq!(imported.len(), 1, "one file should be imported");

    let id = imported[0].asset_id;
    let entry = import_record(&service, "assets/payload.txt");
    let output = primary_output(&entry, id);
    let artifact = resolved_output_path(&service, id);
    assert!(artifact.exists(), "artifact must exist after import");

    let artifact_content = fs::read(&artifact).expect("read artifact");
    assert_eq!(artifact_content, content, "artifact must match source");

    let expected_hash = hash_bytes(content);
    assert_eq!(
        output.object_sha256, expected_hash,
        "manifest object digest must equal hash_bytes of copied content"
    );
    assert!(output.dependencies.is_empty());

    fs::remove_dir_all(&asset_dir).ok();
}

/// Test 4: Import "a.txt" and "b.txt" with the same content; verify each path gets
/// a distinct AssetId and registry lookup works for both. This simulates registry
/// behavior when tracking files before and after a rename.
#[test]
fn rename_source_tracking_distinct_ids_per_path() {
    let asset_dir = make_temp_dir("rename-src");

    let content = b"shared content";
    fs::write(asset_dir.join("a.txt"), content).expect("write a.txt");
    fs::write(asset_dir.join("b.txt"), content).expect("write b.txt");

    let service = test_service(&asset_dir);
    service.import_all().expect("import_all");

    let registry = registry_snapshot(&service);
    let id_a = registry
        .lookup_by_path("assets/a.txt")
        .expect("registry entry for a.txt")
        .id();

    let id_b = registry
        .lookup_by_path("assets/b.txt")
        .expect("registry entry for b.txt")
        .id();

    assert_ne!(
        id_a, id_b,
        "two distinct paths must produce distinct AssetIds even with identical content"
    );
    assert_eq!(
        primary_output(&import_record(&service, "assets/a.txt"), id_a).object_sha256,
        primary_output(&import_record(&service, "assets/b.txt"), id_b).object_sha256,
        "identical imported bytes must share one object digest"
    );
    assert_eq!(
        resolved_output_path(&service, id_a),
        resolved_output_path(&service, id_b),
        "identical imported bytes must resolve to the same immutable object"
    );

    assert_eq!(
        registry
            .lookup(id_a)
            .expect("lookup id_a")
            .path(),
        "assets/a.txt"
    );
    assert_eq!(
        registry
            .lookup(id_b)
            .expect("lookup id_b")
            .path(),
        "assets/b.txt"
    );

    fs::remove_dir_all(&asset_dir).ok();
}

/// Test 5: Import 2 files, serialize the manifest to TOML, replace UUID strings
/// with deterministic placeholders, and snapshot the stabilized result. This gives
/// a stable snapshot of the manifest structure regardless of random UUIDs.
#[test]
fn import_manifest_snapshot() {
    let asset_dir = make_temp_dir("manifest-snap");

    fs::write(asset_dir.join("mesh.txt"), b"mesh data").expect("write mesh.txt");
    fs::write(asset_dir.join("texture.json"), b"{\"w\":256,\"h\":256}")
        .expect("write texture.json");

    let service = test_service(&asset_dir);
    service.import_all().expect("import_all");

    let manifest_toml = manifest_snapshot(&service)
        .to_toml()
        .expect("manifest to_toml");

    let registry = registry_snapshot(&service);
    let id_mesh = registry
        .lookup_by_path("assets/mesh.txt")
        .expect("mesh registry entry")
        .id();
    let id_texture = registry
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

    let mut stabilized = manifest_toml.replace(asset_dir.to_string_lossy().as_ref(), "<asset-dir>");
    for (real_id, placeholder) in &id_pairs {
        stabilized = stabilized.replace(real_id.as_str(), placeholder);
    }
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
}

/// Test 6: A file with an unsupported extension causes import_file to return Err
/// because no registered importer handles it. CopyImporter handles txt/json/toml/yaml
/// only; .glb has no handler.
#[test]
fn corrupt_file_import_error() {
    let asset_dir = make_temp_dir("corrupt");

    let garbage = vec![0xFFu8, 0xFEu8, 0xFDu8, 0x00u8, 0x01u8];
    let corrupt_path = asset_dir.join("corrupt.glb");
    fs::write(&corrupt_path, &garbage).expect("write corrupt.glb");

    let service = test_service(&asset_dir);
    let error = service
        .import_file(&corrupt_path)
        .expect_err("import of a file with unsupported extension must return Err");
    assert_eq!(
        error.phase(),
        acacia_import_protocol::ImportFailurePhase::Preparation,
        "{error}"
    );
    assert_eq!(
        error.kind(),
        acacia_import_protocol::ImportFailureKind::InvalidInput,
        "{error}"
    );
    assert!(
        matches!(
            error.context(),
            acacia_import_protocol::ImportFailureContext::Source { source_path, .. }
                if source_path.ends_with("corrupt.glb")
        ),
        "{error}"
    );

    fs::remove_dir_all(&asset_dir).ok();
}

/// Test 7: Import a 1 MB file; verify no crash, its artifact has the correct
/// byte length, and manifest records the right hash.
#[test]
fn large_file_import_succeeds() {
    let asset_dir = make_temp_dir("large");

    let large_content: Vec<u8> = (0u8..=255).cycle().take(1024 * 1024).collect();
    fs::write(asset_dir.join("large.txt"), &large_content).expect("write large.txt");

    let service = test_service(&asset_dir);
    let imported = service.import_all().expect("import large file");
    assert_eq!(imported.len(), 1, "one file must be imported");

    let id = imported[0].asset_id;
    let entry = import_record(&service, "assets/large.txt");
    let output = primary_output(&entry, id);
    let artifact = resolved_output_path(&service, id);
    assert!(artifact.exists(), "artifact for large asset must exist");

    let imported = fs::read(&artifact).expect("read large artifact");
    assert_eq!(imported.len(), 1024 * 1024, "artifact must be 1 MB");

    let expected_hash = hash_bytes(&large_content);
    assert_eq!(
        output.object_sha256, expected_hash,
        "manifest object digest must be correct for large file"
    );

    fs::remove_dir_all(&asset_dir).ok();
}

#[test]
fn delete_source_is_not_reported_as_stale() {
    let asset_dir = make_temp_dir("stale-detect");

    let source = asset_dir.join("item.txt");
    fs::write(&source, b"some content").expect("write item.txt");

    let service = test_service(&asset_dir);
    service.import_all().expect("import");

    let stale_before = service.stale_assets().expect("stale before delete");
    assert!(
        stale_before.is_empty(),
        "nothing should be stale right after import"
    );

    fs::remove_file(&source).expect("delete source");

    assert!(service.stale_assets().expect("stale after delete").is_empty());

    fs::remove_dir_all(&asset_dir).ok();
}

/// Test 9: Import two files, delete one source, verify the manifest retains the entry
/// for the deleted file (no automatic cleanup). A fresh manifest (representing a
/// re-initialized session without prior data) has no action for the deleted asset.
#[test]
fn delete_source_manifest_cleanup() {
    let asset_dir = make_temp_dir("manifest-cleanup");

    fs::write(asset_dir.join("keep.txt"), b"keep this").expect("write keep.txt");
    fs::write(asset_dir.join("delete_me.txt"), b"delete this").expect("write delete_me.txt");

    let service = test_service(&asset_dir);
    service.import_all().expect("initial import");

    let id_deleted = registry_snapshot(&service)
        .lookup_by_path("assets/delete_me.txt")
        .expect("registry entry for delete_me.txt")
        .id();
    let deleted_record = import_record(&service, "assets/delete_me.txt");
    let deleted_output = primary_output(&deleted_record, id_deleted);
    assert_eq!(deleted_output.asset_id, id_deleted);
    assert!(resolved_output_path(&service, id_deleted).is_file());
    let deleted_key = AssetKey::project("assets/delete_me.txt").unwrap();
    assert!(
        manifest_snapshot(&service).get(&deleted_key).is_some(),
        "manifest must have an entry for the file before deletion"
    );

    fs::remove_file(asset_dir.join("delete_me.txt")).expect("delete source");

    assert!(
        manifest_snapshot(&service).get(&deleted_key).is_some(),
        "manifest must still contain the entry for the deleted file (no automatic cleanup)"
    );

    let fresh_manifest =
        ImportManifest::new(ImportTarget::standard("linux", ImportRole::Client).unwrap());
    assert!(
        fresh_manifest.get(&deleted_key).is_none(),
        "a fresh manifest must have no action for the deleted asset"
    );

    fs::remove_dir_all(&asset_dir).ok();
}

/// A batch whose sources are all current starts no worker request, so only the
/// batch itself can see the flag of the service's preparation control.
#[test]
fn import_all_report_ends_canceled_on_the_control_flag_with_nothing_left_to_import() {
    let asset_dir = make_temp_dir("cancel-current");
    fs::write(asset_dir.join("a.txt"), b"current content").expect("write a.txt");
    let project_root = asset_dir.parent().expect("asset directory has project root");
    fs::write(
        project_root.join("acacia.toml"),
        "[project]\nname = 'cancel-current'\n[engine.packages]\nenabled = []\n",
    )
    .expect("write project manifest");
    let canceled = Arc::new(AtomicBool::new(false));
    let service = ProjectImportService::open_with_registry_validation_mode(
        project_root,
        RuntimeRole::Client,
        &ImportTarget::standard("linux", ImportRole::Client).unwrap(),
        RegistryValidationMode::Strict,
        ImportPreparationControl {
            canceled: Arc::clone(&canceled),
            worker: Some(support::fixture_worker_path()),
            ..Default::default()
        },
    )
    .expect("open project import service");
    let (_, first) = service.import_all_report().expect("import with an unset flag");
    assert_eq!(first.executed_count, 1);
    let (_, second) = service.import_all_report().expect("import current sources");
    assert_eq!(second.executed_count, 0);

    canceled.store(true, Ordering::Release);
    let failure = service
        .import_all_report()
        .expect_err("a canceled batch must not succeed");
    assert_eq!(failure.kind(), ImportFailureKind::Canceled);
    let process = failure.into_process().expect("a canceled batch carries its process error");
    assert_eq!(process.kind, ProcessRunErrorKind::Canceled);
    assert!(process.cleanup_complete);
}
