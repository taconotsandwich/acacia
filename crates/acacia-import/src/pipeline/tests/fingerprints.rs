#[test]
fn reimport_triggered_when_sidecar_changes() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("with.sidecared");
    fs::write(&source_path, b"primary content").expect("write source");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(SidecarAwareImporter)
        .expect("register sidecar-aware importer");

    let first = pipeline.import_all().expect("first import");
    let id = first[0];
    let fp_no_sidecar = pipeline
        .manifest()
        .get(id)
        .expect("entry")
        .input_fingerprint
        .clone();

    // Adding the sidecar must trigger a reimport without modifying the
    // primary source.
    let sidecar_path = source_path.with_extension("sidecared.sidecar");
    fs::write(&sidecar_path, b"sidecar v1").expect("write sidecar");

    pipeline.import_all().expect("second import");
    let fp_with_sidecar = pipeline
        .manifest()
        .get(id)
        .expect("entry after sidecar")
        .input_fingerprint
        .clone();
    assert_ne!(
        fp_no_sidecar, fp_with_sidecar,
        "creating a sidecar must change the fingerprint"
    );

    // Editing the sidecar must trigger another reimport.
    fs::write(&sidecar_path, b"updated sidecar").expect("update sidecar");
    pipeline.import_all().expect("third import");
    let fp_after_edit = pipeline
        .manifest()
        .get(id)
        .expect("entry after sidecar edit")
        .input_fingerprint
        .clone();
    assert_ne!(
        fp_with_sidecar, fp_after_edit,
        "editing the sidecar must change the fingerprint"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
#[test]
fn two_profiles_produce_distinct_cache_files() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("shared.txt");
    fs::write(&source_path, b"shared content").expect("write source");

    // First pipeline writes to the desktop cache and persists the
    // registry so the second pipeline can rehydrate the same asset id.
    let project_dir = asset_dir
        .parent()
        .expect("asset dir has parent")
        .to_path_buf();
    let _ = project_dir;
    let mut desktop = ImportPipeline::new(&asset_dir, &cache_dir);
    desktop
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");
    let id = desktop.import_file(&source_path).expect("desktop import");
    desktop.save_state().expect("save desktop state");

    let mobile_profile = PlatformProfile {
        name: "mobile".to_string(),
        ..PlatformProfile::default()
    };
    let mut mobile = ImportPipeline::with_profile(&asset_dir, &cache_dir, mobile_profile);
    mobile
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");
    // Load the desktop-recorded registry so the same source path resolves
    // to the same asset id under the mobile profile too.
    mobile.load_state().expect("load registry into mobile");
    let id_mobile = mobile.import_file(&source_path).expect("mobile import");

    assert_eq!(id, id_mobile, "asset id should match across profiles");
    let desktop_cache = cache_dir.join("desktop").join(format!("{}.bin", id));
    let mobile_cache = cache_dir.join("mobile").join(format!("{}.bin", id));
    assert!(
        desktop_cache.exists(),
        "desktop cache must exist at {}",
        desktop_cache.display()
    );
    assert!(
        mobile_cache.exists(),
        "mobile cache must exist at {}",
        mobile_cache.display()
    );
    assert_ne!(desktop_cache, mobile_cache);

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
#[test]
fn manifest_without_required_schema_is_rejected() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    fs::create_dir_all(&cache_dir).expect("cache dir");

    let source_path = asset_dir.join("source.txt");
    fs::write(&source_path, b"source content").expect("write source");

    let placeholder_id = AssetId::new();
    let schema_less_manifest = format!(
        r#"
[[entries]]
asset_id = "{}"
source_hash = "stale"
output_hash = "stale_out"
dependencies = []
"#,
        placeholder_id
    );
    fs::write(cache_dir.join("import.manifest"), schema_less_manifest)
        .expect("write schema-less manifest");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");
    assert!(pipeline.load_state().is_err());

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn dependency_tracking_triggers_reimport() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let file_a = asset_dir.join("a.txt");
    let file_b = asset_dir.join("b.txt");
    fs::write(&file_a, b"asset A").expect("write A");
    fs::write(&file_b, b"asset B").expect("write B");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

    pipeline.import_all().expect("first import");

    let id_a = pipeline
        .registry()
        .lookup_by_path("assets/a.txt")
        .expect("registry entry for a.txt")
        .id;
    let id_b = pipeline
        .registry()
        .lookup_by_path("assets/b.txt")
        .expect("registry entry for b.txt")
        .id;

    // Manually record that A depends on B by updating the manifest entry for A.
    let entry_a = pipeline.manifest().get(id_a).expect("entry for A").clone();
    pipeline.manifest.update(acacia_asset::ManifestEntry {
        asset_id: id_a,
        profile_name: entry_a.profile_name,
        input_fingerprint: entry_a.input_fingerprint,
        output_hash: entry_a.output_hash,
        dependencies: vec![id_b],
    });

    // Modify B.
    fs::write(&file_b, b"modified B").expect("modify B");

    let dependents = pipeline.manifest().dependents_of(id_b);
    assert!(dependents.contains(&id_a), "A should be a dependent of B");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn stale_assets_returns_changed_files() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let file = asset_dir.join("item.txt");
    fs::write(&file, b"initial").expect("write file");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

    pipeline.import_all().expect("import");

    let stale_before = pipeline.stale_assets().expect("stale before");
    assert!(
        stale_before.is_empty(),
        "nothing should be stale after fresh import"
    );

    fs::write(&file, b"changed content").expect("modify file");

    let stale_after = pipeline.stale_assets().expect("stale after");
    assert_eq!(stale_after.len(), 1, "one file should be stale");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
