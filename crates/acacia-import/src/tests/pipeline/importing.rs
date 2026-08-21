#[test]
fn import_all_empty_dir() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);

    let imported = pipeline.import_all().expect("import_all failed");
    assert!(imported.is_empty());

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_all_executes_a_claimed_source_only_through_its_owner() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().unwrap().to_path_buf();
    let source = asset_dir.join("hero.sidecared");
    let sidecar = asset_dir.join("hero.sidecared.sidecar");
    fs::write(&source, b"source").expect("write source");
    fs::write(&sidecar, b"sidecar").expect("write sidecar");

    {
        let mut initial =
            pipeline_with_importer(&asset_dir, &project_root, StubTextureImporter);
        let outcomes = initial.import_all().expect("import standalone sidecar");
        assert_eq!(outcomes.len(), 1);
    }

    let mut pipeline = pipeline_with_packages(
        &asset_dir,
        &project_root,
        acacia_asset::ImportTarget::default(),
        [
            SidecarAwareImporter.package(),
            StubTextureImporter.package(),
        ],
    );
    let outcomes = pipeline.import_all().expect("import claimed source owner");
    let source_key = acacia_asset::AssetKey::project("hero.sidecared").unwrap();
    let sidecar_key = acacia_asset::AssetKey::project("hero.sidecared.sidecar").unwrap();

    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        outcomes[0].asset_id,
        pipeline
            .registry()
            .lookup_by_key(&source_key)
            .expect("owner source identity")
            .id()
    );
    assert!(pipeline.registry().lookup_by_key(&sidecar_key).is_some());
    assert!(pipeline.manifest().get(&source_key).is_some());
    assert!(pipeline.manifest().get(&sidecar_key).is_none());

    fs::remove_dir_all(&project_root).ok();
}

#[cfg(all(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
#[test]
fn import_plan_orders_referenced_image_before_acaciadata() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();
    let animation_dir = asset_dir.join("anims");
    let texture_dir = asset_dir.join("textures");
    fs::create_dir_all(&animation_dir).expect("animation dir");
    fs::create_dir_all(&texture_dir).expect("texture dir");
    let animation_path = animation_dir.join("clip.acaciadata");
    let texture_path = texture_dir.join("sheet.png");
    fs::write(
        &animation_path,
        br#"type = "acacia.animation2d.animationclip2d"
schema = "acacia.animation_clip_2d"
repeat_count = 0
direction = "forward"

[[frames]]
sprite = "project://assets/textures/sheet.png#sprite/idle.acaciadata"
duration = 1.0
"#,
    )
    .expect("animation source");
    fs::write(&texture_path, b"texture").expect("image source");

    let mut pipeline = pipeline_with_packages(
        &asset_dir,
        &cache_dir,
        acacia_asset::ImportTarget::default(),
        [
            "acacia-rendering",
            "acacia-rendering2d",
            "acacia-animation2d",
            "acacia-animation3d",
        ],
    );
    pipeline.load_state().expect("load import state");
    let cancellation = ImportBatchCancellation::new();
    let mut ignore = |_| {};
    let mut reporter = ImportBatchProgressReporter::new(&cancellation, &mut ignore);
    let planned = pipeline
        .plan_import_batch(&mut reporter)
        .expect("plan dependency-ordered imports")
        .into_dependency_order();
    let image_position = planned
        .iter()
        .position(|action| action.path == texture_path)
        .expect("image action planned");
    let animation_position = planned
        .iter()
        .position(|action| action.path == animation_path)
        .expect("acaciadata action planned");
    assert!(
        image_position < animation_position,
        "declared asset dependencies must order producers before consumers"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn copy_importer_copies_to_cache() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();

    let source_path = asset_dir.join("hello.txt");
    fs::write(&source_path, b"hello world").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);

    let imported = pipeline.import_all().expect("import_all failed");
    assert_eq!(imported.len(), 1);

    let id = imported[0].asset_id;
    let expected_cache_file = resolved_output_path(&pipeline, id);
    assert!(expected_cache_file.exists(), "cache file should exist");

    let cached_content = fs::read(&expected_cache_file).expect("read cache");
    assert_eq!(cached_content, b"hello world");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_rejects_an_output_outside_its_savepoint() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();
    let source_path = asset_dir.join("asset.crosstarget");
    fs::write(&source_path, b"source").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, CrossTargetOutputImporter);
    let error = pipeline
        .import_file(&source_path)
        .expect_err("cross-target output must fail");

    assert!(error.to_string().contains("savepoint"));
    assert!(pipeline.registry().all_entries().is_empty());
    assert!(pipeline.manifest().is_empty());
    drop(pipeline);
    assert!(acacia_asset::ProjectImportStore::open(&cache_dir)
        .expect("open store after rejected output")
        .generation_sha256()
        .is_none());

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
#[test]
fn import_all_skips_hidden_files_and_directories() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();

    fs::write(asset_dir.join("kept.txt"), b"kept").expect("write visible file");
    fs::write(asset_dir.join(".gitignore"), b"build/").expect("write hidden file");
    // Tool cache nested inside the asset tree, like the script build's
    // assets/scripts/.acacia-cache/ obj artifacts.
    let nested_cache = asset_dir.join("scripts/.acacia-cache/obj");
    fs::create_dir_all(&nested_cache).expect("create hidden dir");
    fs::write(nested_cache.join("project.assets.json"), b"{}").expect("write cache artifact");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);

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
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();

    let source_path = asset_dir.join("hero.multi");
    fs::write(&source_path, b"source").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, MultiOutputImporter);

    let primary_id = pipeline
        .import_file(&source_path)
        .expect("import_file")
        .asset_id;
    let primary_entry = pipeline
        .registry()
        .lookup_by_path("assets/hero.multi")
        .expect("primary registry entry");
    assert_eq!(primary_entry.id(), primary_id);
    assert_eq!(primary_entry.type_name(), "acacia.mesh.mesh");

    let material_entry = pipeline
        .registry()
        .lookup_by_path("assets/hero.multi#material/0.acaciadata")
        .expect("material subasset registry entry");
    assert_eq!(material_entry.type_name(), "Material");

    assert!(resolved_output_path(&pipeline, primary_id).exists());
    assert!(resolved_output_path(&pipeline, material_entry.id()).exists());
    assert!(pipeline.manifest().output(primary_id).is_some());
    assert_eq!(
        pipeline
            .manifest()
            .output(material_entry.id())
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
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();

    let source_path = asset_dir.join("hero.multi");
    fs::write(&source_path, b"source").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, MultiOutputImporter);

    pipeline.import_all().expect("first import");
    assert_eq!(
        pipeline
            .registry()
            .lookup_by_path("assets/hero.multi")
            .map(|entry| entry.type_name()),
        Some("acacia.mesh.mesh")
    );

    pipeline.import_all().expect("unchanged import");
    assert_eq!(
        pipeline
            .registry()
            .lookup_by_path("assets/hero.multi")
            .map(|entry| entry.type_name()),
        Some("acacia.mesh.mesh")
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn reimport_reconciles_disappearing_subassets_after_all_outputs_validate() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();
    let source_path = asset_dir.join("hero.shrink");
    let unrelated_path = asset_dir.join("other.shrink");
    fs::write(&source_path, "with-child").expect("write source");
    fs::write(&unrelated_path, "with-child").expect("write unrelated source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, ShrinkingOutputImporter);
    pipeline.import_file(&source_path).expect("first import");
    pipeline
        .import_file(&unrelated_path)
        .expect("unrelated import");

    let child_path = "assets/hero.shrink#child/0.acaciadata";
    let child_id = pipeline
        .registry()
        .lookup_by_path(child_path)
        .expect("child registry entry")
        .id();
    let child_cache = resolved_output_path(&pipeline, child_id);
    let unrelated_child_id = pipeline
        .registry()
        .lookup_by_path("assets/other.shrink#child/0.acaciadata")
        .expect("unrelated child")
        .id();
    let unrelated_cache = resolved_output_path(&pipeline, unrelated_child_id);
    assert!(child_cache.exists());
    assert!(unrelated_cache.exists());

    // A failed replacement validates its primary first, then fails on a
    // missing child artifact. Reconciliation must not run in this case.
    fs::write(&source_path, "invalid").expect("write invalid source");
    assert!(pipeline.import_file(&source_path).is_err());
    assert!(pipeline.registry().lookup(child_id).is_some());
    assert!(pipeline.manifest().output(child_id).is_some());
    assert!(child_cache.exists());

    fs::write(&source_path, "without-child").expect("write shrunken source");
    pipeline
        .import_file(&source_path)
        .expect("successful shrinking reimport");

    assert!(pipeline.registry().lookup(child_id).is_none());
    assert!(pipeline.registry().lookup_by_path(child_path).is_none());
    assert!(pipeline.manifest().output(child_id).is_none());
    assert!(
        child_cache.exists(),
        "immutable prior-generation artifact is retained"
    );

    assert!(pipeline.registry().lookup(unrelated_child_id).is_some());
    assert!(pipeline.manifest().output(unrelated_child_id).is_some());
    assert!(unrelated_cache.exists(), "unrelated source cache survives");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_file_derives_subasset_identity_from_source_and_fragment() {
    let project_dir = make_temp_dir();
    let asset_dir = project_dir.join("assets");
    fs::create_dir_all(&asset_dir).expect("create asset directory");

    let source_id = acacia_core::AssetId::new();
    let subasset_id = acacia_core::AssetId::subasset(source_id, "material/0.acaciadata");
    let source_path = asset_dir.join("hero.multi");
    fs::write(&source_path, b"source").expect("write source");

    let registry_toml = format!(
        r#"
schema = 2

[[assets]]
id = "{source_id}"
path = "assets/hero.multi"
key = "project://assets/hero.multi"
type_name = "acacia.mesh.mesh"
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
    let mut store_write =
        acacia_asset::ProjectImportStore::begin_write(&project_dir).expect("begin store write");
    *store_write.registry_mut() =
        acacia_asset::AssetRegistry::from_toml(&registry_toml).expect("parse registry");
    store_write.commit().expect("commit registry");

    let mut pipeline = pipeline_with_importer(&asset_dir, &project_dir, MultiOutputImporter);
    pipeline.load_state().expect("load registry state");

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
    assert!(resolved_output_path(&pipeline, subasset_id).exists());

    drop(pipeline);
    fs::remove_dir_all(&project_dir).ok();
}

#[test]
fn import_all_preregisters_paths_for_dependency_resolution() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();

    fs::create_dir_all(asset_dir.join("textures")).expect("texture dir");
    fs::write(asset_dir.join("textures/albedo.png"), b"texture").expect("write texture");
    fs::write(asset_dir.join("model.dep"), b"model").expect("write model");

    let mut pipeline = pipeline_with_packages(
        &asset_dir,
        &cache_dir,
        acacia_asset::ImportTarget::default(),
        [
            PathDependentImporter.package(),
            StubTextureImporter.package(),
        ],
    );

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
            .output(model_id)
            .expect("model manifest output")
            .dependencies,
        vec![texture_id]
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn reimport_skipped_when_action_unchanged() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();

    let source_path = asset_dir.join("data.txt");
    fs::write(&source_path, b"stable content").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);

    let imported_first = pipeline.import_all().expect("first import");
    assert_eq!(imported_first.len(), 1);

    let source_key = acacia_asset::AssetKey::project("data.txt").unwrap();
    let action_after_first = pipeline
        .manifest()
        .get(&source_key)
        .expect("manifest record")
        .action
        .clone();

    let imported_second = pipeline.import_all().expect("second import");
    assert_eq!(imported_second.len(), 1);
    assert!(imported_second[0].is_skipped());

    let action_after_second = pipeline
        .manifest()
        .get(&source_key)
        .expect("manifest record after second import")
        .action
        .clone();

    assert_eq!(
        action_after_first, action_after_second,
        "the complete action must remain equal for unchanged inputs"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn reimport_triggered_when_source_changed() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();

    let source_path = asset_dir.join("changing.txt");
    fs::write(&source_path, b"original content").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);

    let first = pipeline.import_all().expect("first import");
    let id = first[0].asset_id;
    let source_key = acacia_asset::AssetKey::project("changing.txt").unwrap();
    let action_after_first = pipeline
        .manifest()
        .get(&source_key)
        .expect("record")
        .action
        .clone();

    fs::write(&source_path, b"modified content").expect("modify source");

    pipeline.import_all().expect("second import");
    let action_after_second = pipeline
        .manifest()
        .get(&source_key)
        .expect("record after second")
        .action
        .clone();

    assert_ne!(
        action_after_first, action_after_second,
        "the complete action must change after source modification"
    );

    let cached = fs::read(resolved_output_path(&pipeline, id)).expect("read cache");
    assert_eq!(cached, b"modified content");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn missing_object_rebuilds_but_tampered_object_is_not_overwritten() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();
    let source_path = asset_dir.join("guarded.txt");
    fs::write(&source_path, b"trusted output").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, crate::CopyImporter);

    let first = pipeline.import_file(&source_path).expect("first import");
    let output_path = pipeline
        .output_path(first.asset_id)
        .expect("resolve recorded output")
        .expect("recorded output path");

    fs::remove_file(&output_path).expect("remove recorded output");
    let rebuilt_missing = pipeline
        .import_file(&source_path)
        .expect("rebuild missing output");
    assert!(!rebuilt_missing.is_skipped());
    let rebuilt_path = resolved_output_path(&pipeline, first.asset_id);
    assert_eq!(
        fs::read(&rebuilt_path).expect("read rebuilt output"),
        b"trusted output"
    );

    fs::write(&rebuilt_path, b"tampered").expect("tamper output");
    let tamper_error = pipeline
        .import_file(&source_path)
        .expect_err("tampered immutable object must be rejected");
    assert!(tamper_error
        .to_string()
        .contains("does not match its SHA-256 digest"));
    assert_eq!(
        fs::read(&rebuilt_path).expect("read rejected tampered object"),
        b"tampered",
        "import must not overwrite an object that violates its digest"
    );

    fs::remove_file(&rebuilt_path).expect("remove tampered object");
    let rebuilt_tampered = pipeline
        .import_file(&source_path)
        .expect("rebuild after removing tampered object");
    assert!(!rebuilt_tampered.is_skipped());
    let repaired_path = resolved_output_path(&pipeline, first.asset_id);
    assert_eq!(
        fs::read(&repaired_path).expect("read repaired output"),
        b"trusted output"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn changing_output_content_for_same_asset_keeps_immutable_old_object() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();
    let source_path = asset_dir.join("asset.switch");
    fs::write(&source_path, "bin").expect("write first mode");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, ExtensionSwitchingImporter);

    let first = pipeline.import_file(&source_path).expect("first import");
    let old_path = pipeline
        .output_path(first.asset_id)
        .expect("resolve old output")
        .expect("old output path");
    assert!(old_path.exists());
    assert_eq!(
        fs::read(&old_path).expect("read old object"),
        b"artifact:bin"
    );
    let old_digest = pipeline
        .manifest()
        .output(first.asset_id)
        .expect("first manifest output")
        .object_sha256
        .clone();

    fs::write(&source_path, "tex").expect("write second mode");
    let second = pipeline.import_file(&source_path).expect("second import");
    let new_path = pipeline
        .output_path(second.asset_id)
        .expect("resolve new output")
        .expect("new output path");

    assert_eq!(second.asset_id, first.asset_id);
    assert!(new_path.exists());
    assert_eq!(
        fs::read(&new_path).expect("read new object"),
        b"artifact:tex"
    );
    let new_digest = pipeline
        .manifest()
        .output(second.asset_id)
        .expect("second manifest output")
        .object_sha256
        .clone();
    assert_ne!(new_digest, old_digest);
    assert_ne!(new_path, old_path);
    assert!(old_path.exists(), "the prior object remains immutable");
    assert!(second.artifacts.iter().any(|artifact| {
        artifact.asset_id == first.asset_id
            && artifact.kind == ArtifactChangeKind::Updated
            && artifact.object_sha256 == new_digest
            && artifact.output_path == new_path
    }));

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
