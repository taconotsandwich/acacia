#[test]
fn import_all_empty_dir() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

    let imported = pipeline.import_all().expect("import_all failed");
    assert!(imported.is_empty());

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
#[test]
fn copy_importer_copies_to_cache() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("hello.txt");
    fs::write(&source_path, b"hello world").expect("write source");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

    let imported = pipeline.import_all().expect("import_all failed");
    assert_eq!(imported.len(), 1);

    let id = imported[0];
    let expected_cache_file = cache_dir.join("desktop").join(format!("{}.bin", id));
    assert!(expected_cache_file.exists(), "cache file should exist");

    let cached_content = fs::read(&expected_cache_file).expect("read cache");
    assert_eq!(cached_content, b"hello world");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
#[test]
fn import_all_skips_hidden_files_and_directories() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    fs::write(asset_dir.join("kept.txt"), b"kept").expect("write visible file");
    fs::write(asset_dir.join(".gitignore"), b"build/").expect("write hidden file");
    // Tool cache nested inside the asset tree, like the script build's
    // assets/scripts/.acacia-cache/ obj artifacts.
    let nested_cache = asset_dir.join("scripts/.acacia-cache/obj");
    fs::create_dir_all(&nested_cache).expect("create hidden dir");
    fs::write(nested_cache.join("project.assets.json"), b"{}").expect("write cache artifact");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

    let imported = pipeline.import_all().expect("import_all failed");
    assert_eq!(imported.len(), 1, "only the visible file imports");
    let entry = pipeline
        .registry()
        .lookup_by_path("assets/kept.txt")
        .expect("visible file registered");
    assert_eq!(entry.id, imported[0]);

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_file_records_typed_subasset_outputs() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("hero.multi");
    fs::write(&source_path, b"source").expect("write source");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(MultiOutputImporter)
        .expect("register multi-output importer");

    let primary_id = pipeline.import_file(&source_path).expect("import_file");
    let primary_entry = pipeline
        .registry()
        .lookup_by_path("assets/hero.multi")
        .expect("primary registry entry");
    assert_eq!(primary_entry.id, primary_id);
    assert_eq!(primary_entry.type_name.as_deref(), Some("Mesh"));

    let material_entry = pipeline
        .registry()
        .lookup_by_path("assets/hero.multi#material/0.acaciadata")
        .expect("material subasset registry entry");
    assert_eq!(material_entry.type_name.as_deref(), Some("Material"));

    assert!(cache_dir
        .join("desktop")
        .join(format!("{}.bin", primary_id))
        .exists());
    assert!(cache_dir
        .join("desktop")
        .join(format!("{}.bin", material_entry.id))
        .exists());
    assert!(pipeline.manifest().get(primary_id).is_some());
    assert_eq!(
        pipeline
            .manifest()
            .get(material_entry.id)
            .expect("material manifest entry")
            .dependencies,
        vec![primary_id]
    );
    assert!(pipeline.stale_assets().expect("stale assets").is_empty());

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn skipped_import_preserves_importer_output_type() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("hero.multi");
    fs::write(&source_path, b"source").expect("write source");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(MultiOutputImporter)
        .expect("register multi-output importer");

    pipeline.import_all().expect("first import");
    assert_eq!(
        pipeline
            .registry()
            .lookup_by_path("assets/hero.multi")
            .and_then(|entry| entry.type_name.as_deref()),
        Some("Mesh")
    );

    pipeline.import_all().expect("unchanged import");
    assert_eq!(
        pipeline
            .registry()
            .lookup_by_path("assets/hero.multi")
            .and_then(|entry| entry.type_name.as_deref()),
        Some("Mesh")
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn reimport_reconciles_disappearing_subassets_after_all_outputs_validate() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let source_path = asset_dir.join("hero.shrink");
    let unrelated_path = asset_dir.join("other.shrink");
    fs::write(&source_path, "with-child").expect("write source");
    fs::write(&unrelated_path, "with-child").expect("write unrelated source");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(ShrinkingOutputImporter)
        .expect("register shrinking importer");
    pipeline.import_file(&source_path).expect("first import");
    pipeline
        .import_file(&unrelated_path)
        .expect("unrelated import");

    let child_path = "assets/hero.shrink#child/0.tex";
    let child_id = pipeline
        .registry()
        .lookup_by_path(child_path)
        .expect("child registry entry")
        .id;
    let child_cache = cache_dir.join("desktop").join(format!("{child_id}.tex"));
    let mobile_cache = cache_dir.join("mobile").join(format!("{child_id}.anim"));
    fs::create_dir_all(mobile_cache.parent().unwrap()).expect("mobile cache dir");
    fs::write(&mobile_cache, b"mobile child").expect("mobile child cache");
    pipeline.manifest.update(acacia_asset::ManifestEntry {
        asset_id: child_id,
        profile_name: "mobile".to_string(),
        input_fingerprint: "mobile-fingerprint".to_string(),
        output_hash: acacia_asset::hash_bytes(b"mobile child"),
        dependencies: Vec::new(),
    });

    let unrelated_child_id = pipeline
        .registry()
        .lookup_by_path("assets/other.shrink#child/0.tex")
        .expect("unrelated child")
        .id;
    let unrelated_cache = cache_dir
        .join("desktop")
        .join(format!("{unrelated_child_id}.tex"));
    assert!(child_cache.exists());
    assert!(mobile_cache.exists());
    assert!(unrelated_cache.exists());

    // A failed replacement validates its primary first, then fails on a
    // missing child artifact. Reconciliation must not run in this case.
    fs::write(&source_path, "invalid").expect("write invalid source");
    assert!(pipeline.import_file(&source_path).is_err());
    assert!(pipeline.registry().lookup(child_id).is_some());
    assert!(pipeline.manifest().get(child_id).is_some());
    assert!(child_cache.exists());
    assert!(mobile_cache.exists());

    fs::write(&source_path, "without-child").expect("write shrunken source");
    pipeline
        .import_file(&source_path)
        .expect("successful shrinking reimport");

    assert!(pipeline.registry().lookup(child_id).is_none());
    assert!(pipeline.registry().lookup_by_path(child_path).is_none());
    assert!(pipeline.manifest().get(child_id).is_none());
    assert!(pipeline
        .manifest()
        .get_for_profile(child_id, "mobile")
        .is_none());
    assert!(!child_cache.exists(), "non-bin desktop artifact is removed");
    assert!(!mobile_cache.exists(), "other profile artifact is removed");

    assert!(pipeline.registry().lookup(unrelated_child_id).is_some());
    assert!(pipeline.manifest().get(unrelated_child_id).is_some());
    assert!(unrelated_cache.exists(), "unrelated source cache survives");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_file_preserves_canonical_registry_subasset_identity() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let state_dir = make_temp_dir();

    let source_id = acacia_core::AssetId::new();
    let subasset_id = acacia_core::AssetId::new();
    let source_path = asset_dir.join("hero.multi");
    fs::write(&source_path, b"source").expect("write source");

    let registry_toml = format!(
        r#"
schema = 1

[[assets]]
id = "{source_id}"
path = "assets/hero.multi"
key = "project://assets/hero.multi"
type_name = "Mesh"
labels = []

[[assets]]
id = "{subasset_id}"
path = "assets/hero.multi#material/0.acaciadata"
key = "project://assets/hero.multi#material/0.acaciadata"
type_name = "Material"
labels = []
"#
    );
    let registry_path = state_dir.join("assets.registry");
    let manifest_path = state_dir.join("import.manifest");
    fs::write(&registry_path, registry_toml).expect("write registry");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(MultiOutputImporter)
        .expect("register multi-output importer");
    pipeline
        .load_state_from_paths(&registry_path, &manifest_path)
        .expect("load registry state");

    let imported_id = pipeline.import_file(&source_path).expect("import_file");
    assert_eq!(imported_id, source_id);

    let material_entry = pipeline
        .registry()
        .lookup_by_path("assets/hero.multi#material/0.acaciadata")
        .expect("material subasset registry entry");
    assert_eq!(material_entry.id, subasset_id);
    assert!(cache_dir
        .join("desktop")
        .join(format!("{subasset_id}.bin"))
        .exists());

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
    fs::remove_dir_all(&state_dir).ok();
}

#[test]
fn import_all_preregisters_paths_for_dependency_resolution() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    fs::create_dir_all(asset_dir.join("textures")).expect("texture dir");
    fs::write(asset_dir.join("textures/albedo.png"), b"texture").expect("write texture");
    fs::write(asset_dir.join("model.dep"), b"model").expect("write model");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(PathDependentImporter)
        .expect("register dependent importer");
    pipeline
        .register_importer(StubTextureImporter)
        .expect("register texture importer");

    pipeline.import_all().expect("import_all");

    let model_id = pipeline
        .registry()
        .lookup_by_path("assets/model.dep")
        .expect("model id")
        .id;
    let texture_id = pipeline
        .registry()
        .lookup_by_path("assets/textures/albedo.png")
        .expect("texture id")
        .id;
    assert_eq!(
        pipeline
            .manifest()
            .get(model_id)
            .expect("model manifest")
            .dependencies,
        vec![texture_id]
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn reimport_skipped_when_fingerprint_unchanged() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("data.txt");
    fs::write(&source_path, b"stable content").expect("write source");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

    let imported_first = pipeline.import_all().expect("first import");
    assert_eq!(imported_first.len(), 1);
    let id = imported_first[0];

    let fp_after_first = pipeline
        .manifest()
        .get(id)
        .expect("manifest entry")
        .input_fingerprint
        .clone();

    let imported_second = pipeline.import_all().expect("second import");
    assert_eq!(imported_second.len(), 1);

    let fp_after_second = pipeline
        .manifest()
        .get(id)
        .expect("manifest entry after second import")
        .input_fingerprint
        .clone();

    assert_eq!(
        fp_after_first, fp_after_second,
        "fingerprint should not change on second import"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn reimport_triggered_when_source_changed() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_path = asset_dir.join("changing.txt");
    fs::write(&source_path, b"original content").expect("write source");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

    let first = pipeline.import_all().expect("first import");
    let id = first[0];
    let fp_after_first = pipeline
        .manifest()
        .get(id)
        .expect("entry")
        .input_fingerprint
        .clone();

    fs::write(&source_path, b"modified content").expect("modify source");

    pipeline.import_all().expect("second import");
    let fp_after_second = pipeline
        .manifest()
        .get(id)
        .expect("entry after second")
        .input_fingerprint
        .clone();

    assert_ne!(
        fp_after_first, fp_after_second,
        "fingerprint should change after source modification"
    );

    let cached =
        fs::read(cache_dir.join("desktop").join(format!("{}.bin", id))).expect("read cache");
    assert_eq!(cached, b"modified content");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
