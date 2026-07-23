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

#[cfg(all(feature = "acacia-render2d", feature = "acacia-animation"))]
#[test]
fn discovery_orders_image_sources_before_referencing_acaciadata() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let animation_dir = asset_dir.join("anims");
    let texture_dir = asset_dir.join("textures");
    fs::create_dir_all(&animation_dir).expect("animation dir");
    fs::create_dir_all(&texture_dir).expect("texture dir");
    let animation_path = animation_dir.join("clip.acaciadata");
    let texture_path = texture_dir.join("sheet.png");
    fs::write(
        &animation_path,
        br#"type = "AnimationClip2D"
schema = "acacia.animation_clip_2d"
repeat_count = 0
direction = "forward"

[[frames]]
sprite = "project://assets/textures/sheet.png#sprite/idle.sprite"
duration = 1.0
"#,
    )
    .expect("animation source");
    fs::write(&texture_path, b"texture").expect("image source");

    let mut pipeline =
        crate::ImporterRegistry::with_defaults().into_pipeline(&asset_dir, &cache_dir);
    let discovered = pipeline
        .discover_importable_files()
        .expect("discover importable files");
    let image_position = discovered
        .iter()
        .position(|path| path == &texture_path)
        .expect("image source discovered");
    let animation_position = discovered
        .iter()
        .position(|path| path == &animation_path)
        .expect("acaciadata source discovered");
    assert!(
        image_position < animation_position,
        "source assets must be discovered before aggregate assets that reference their outputs"
    );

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

    let id = imported[0].asset_id;
    let expected_cache_file = cache_dir
        .join(default_target_cache_key())
        .join(format!("{}.bin", id));
    assert!(expected_cache_file.exists(), "cache file should exist");

    let cached_content = fs::read(&expected_cache_file).expect("read cache");
    assert_eq!(cached_content, b"hello world");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_rejects_an_output_outside_the_active_target() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let source_path = asset_dir.join("asset.crosstarget");
    fs::write(&source_path, b"source").expect("write source");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(CrossTargetOutputImporter)
        .expect("register cross-target importer");
    let error = pipeline
        .import_file(&source_path)
        .expect_err("cross-target output must fail");

    assert!(error.to_string().contains("outside active target"));
    assert!(pipeline.registry().all_entries().is_empty());
    assert!(pipeline.manifest().is_empty());
    assert!(!cache_dir.join("other-target/artifact.bin").exists());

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
    assert_eq!(entry.id(), imported[0].asset_id);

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

    let primary_id = pipeline
        .import_file(&source_path)
        .expect("import_file")
        .asset_id;
    let primary_entry = pipeline
        .registry()
        .lookup_by_path("assets/hero.multi")
        .expect("primary registry entry");
    assert_eq!(primary_entry.id(), primary_id);
    assert_eq!(primary_entry.type_name(), "Mesh");

    let material_entry = pipeline
        .registry()
        .lookup_by_path("assets/hero.multi#material/0.acaciadata")
        .expect("material subasset registry entry");
    assert_eq!(material_entry.type_name(), "Material");

    let target_key = default_target_cache_key();
    assert!(cache_dir
        .join(&target_key)
        .join(format!("{}.bin", primary_id))
        .exists());
    assert!(cache_dir
        .join(&target_key)
        .join(format!("{}.bin", material_entry.id()))
        .exists());
    assert!(pipeline
        .manifest()
        .output_for_profile(primary_id, &target_key)
        .is_some());
    assert_eq!(
        pipeline
            .manifest()
            .output_for_profile(material_entry.id(), &target_key)
            .expect("material manifest output")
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
            .map(|entry| entry.type_name()),
        Some("Mesh")
    );

    pipeline.import_all().expect("unchanged import");
    assert_eq!(
        pipeline
            .registry()
            .lookup_by_path("assets/hero.multi")
            .map(|entry| entry.type_name()),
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
        .id();
    let target_key = default_target_cache_key();
    let child_cache = cache_dir.join(&target_key).join(format!("{child_id}.tex"));
    let unrelated_child_id = pipeline
        .registry()
        .lookup_by_path("assets/other.shrink#child/0.tex")
        .expect("unrelated child")
        .id();
    let unrelated_cache = cache_dir
        .join(&target_key)
        .join(format!("{unrelated_child_id}.tex"));
    assert!(child_cache.exists());
    assert!(unrelated_cache.exists());

    // A failed replacement validates its primary first, then fails on a
    // missing child artifact. Reconciliation must not run in this case.
    fs::write(&source_path, "invalid").expect("write invalid source");
    assert!(pipeline.import_file(&source_path).is_err());
    assert!(pipeline.registry().lookup(child_id).is_some());
    assert!(pipeline
        .manifest()
        .output_for_profile(child_id, &target_key)
        .is_some());
    assert!(child_cache.exists());

    fs::write(&source_path, "without-child").expect("write shrunken source");
    pipeline
        .import_file(&source_path)
        .expect("successful shrinking reimport");

    assert!(pipeline.registry().lookup(child_id).is_none());
    assert!(pipeline.registry().lookup_by_path(child_path).is_none());
    assert!(pipeline
        .manifest()
        .output_for_profile(child_id, &target_key)
        .is_none());
    assert!(!child_cache.exists(), "non-bin target artifact is removed");

    assert!(pipeline.registry().lookup(unrelated_child_id).is_some());
    assert!(pipeline
        .manifest()
        .output_for_profile(unrelated_child_id, &target_key)
        .is_some());
    assert!(unrelated_cache.exists(), "unrelated source cache survives");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_file_derives_subasset_identity_from_source_and_fragment() {
    let project_dir = make_temp_dir();
    let asset_dir = project_dir.join("assets");
    let cache_dir = project_dir.join(".acacia-cache/test");
    fs::create_dir_all(&asset_dir).expect("create asset directory");

    let source_id = acacia_core::AssetId::new();
    let subasset_id =
        acacia_core::AssetId::subasset(source_id, "material/0.acaciadata");
    let source_path = asset_dir.join("hero.multi");
    fs::write(&source_path, b"source").expect("write source");

    let registry_toml = format!(
        r#"
schema = 2

[[assets]]
id = "{source_id}"
path = "assets/hero.multi"
key = "project://assets/hero.multi"
type_name = "Mesh"
labels = []

[assets.importer]
importer_id = "test-multi-output"

[assets.importer.settings]

[[assets]]
id = "{subasset_id}"
path = "assets/hero.multi#material/0.acaciadata"
key = "project://assets/hero.multi#material/0.acaciadata"
type_name = "Material"
labels = []
"#
    );
    let registry_path = project_dir.join("assets.registry");
    let manifest_path = project_dir.join("import.manifest");
    fs::write(&registry_path, registry_toml).expect("write registry");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(MultiOutputImporter)
        .expect("register multi-output importer");
    pipeline
        .load_state_from_paths(&registry_path, &manifest_path)
        .expect("load registry state");

    let imported_id = pipeline
        .import_file(&source_path)
        .expect("import_file")
        .asset_id;
    assert_eq!(imported_id, source_id);

    let material_entry = pipeline
        .registry()
        .lookup_by_path("assets/hero.multi#material/0.acaciadata")
        .expect("material subasset registry entry");
    assert_eq!(material_entry.id(), subasset_id);
    assert!(cache_dir
        .join(default_target_cache_key())
        .join(format!("{subasset_id}.bin"))
        .exists());

    drop(pipeline);
    fs::remove_dir_all(&project_dir).ok();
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
        .id();
    let texture_id = pipeline
        .registry()
        .lookup_by_path("assets/textures/albedo.png")
        .expect("texture id")
        .id();
    assert_eq!(
        pipeline
            .manifest()
            .output_for_profile(model_id, &default_target_cache_key())
            .expect("model manifest output")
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

    let fp_after_first = pipeline
        .manifest()
        .get_for_profile("assets/data.txt", &default_target_cache_key())
        .expect("manifest record")
        .input_fingerprint
        .clone();

    let imported_second = pipeline.import_all().expect("second import");
    assert_eq!(imported_second.len(), 1);
    assert!(imported_second[0].is_skipped());

    let fp_after_second = pipeline
        .manifest()
        .get_for_profile("assets/data.txt", &default_target_cache_key())
        .expect("manifest record after second import")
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
    let id = first[0].asset_id;
    let fp_after_first = pipeline
        .manifest()
        .get_for_profile("assets/changing.txt", &default_target_cache_key())
        .expect("record")
        .input_fingerprint
        .clone();

    fs::write(&source_path, b"modified content").expect("modify source");

    pipeline.import_all().expect("second import");
    let fp_after_second = pipeline
        .manifest()
        .get_for_profile("assets/changing.txt", &default_target_cache_key())
        .expect("record after second")
        .input_fingerprint
        .clone();

    assert_ne!(
        fp_after_first, fp_after_second,
        "fingerprint should change after source modification"
    );

    let cached = fs::read(
        cache_dir
            .join(default_target_cache_key())
            .join(format!("{}.bin", id)),
    )
    .expect("read cache");
    assert_eq!(cached, b"modified content");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn missing_and_tampered_recorded_outputs_force_rebuild() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let source_path = asset_dir.join("guarded.txt");
    fs::write(&source_path, b"trusted output").expect("write source");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(crate::CopyImporter)
        .expect("register copy importer");

    let first = pipeline.import_file(&source_path).expect("first import");
    let output_path = pipeline
        .output_path(first.asset_id)
        .expect("recorded output path");

    fs::remove_file(&output_path).expect("remove recorded output");
    let rebuilt_missing = pipeline
        .import_file(&source_path)
        .expect("rebuild missing output");
    assert!(!rebuilt_missing.is_skipped());
    assert_eq!(fs::read(&output_path).expect("read rebuilt output"), b"trusted output");

    fs::write(&output_path, b"tampered").expect("tamper output");
    let rebuilt_tampered = pipeline
        .import_file(&source_path)
        .expect("rebuild tampered output");
    assert!(!rebuilt_tampered.is_skipped());
    assert_eq!(fs::read(&output_path).expect("read repaired output"), b"trusted output");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn changing_output_path_for_same_asset_removes_old_artifact() {
    let asset_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let source_path = asset_dir.join("asset.switch");
    fs::write(&source_path, "bin").expect("write first mode");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(ExtensionSwitchingImporter)
        .expect("register switching importer");

    let first = pipeline.import_file(&source_path).expect("first import");
    let old_path = pipeline
        .output_path(first.asset_id)
        .expect("old output path");
    assert_eq!(old_path.extension().and_then(|value| value.to_str()), Some("bin"));
    assert!(old_path.exists());

    fs::write(&source_path, "tex").expect("write second mode");
    let second = pipeline.import_file(&source_path).expect("second import");
    let new_path = pipeline
        .output_path(second.asset_id)
        .expect("new output path");

    assert_eq!(second.asset_id, first.asset_id);
    assert_eq!(new_path.extension().and_then(|value| value.to_str()), Some("tex"));
    assert!(new_path.exists());
    assert!(!old_path.exists(), "the prior artifact path must be deleted");
    assert!(second.artifacts.iter().any(|artifact| {
        artifact.asset_id == first.asset_id && artifact.kind == ArtifactChangeKind::Updated
    }));

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
