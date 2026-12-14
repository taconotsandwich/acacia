#[test]
fn full_import_prunes_deleted_sources_and_subassets_from_every_target() {
    let fixture = ActivationFixture::new();
    let removed_path = fixture.project_root.join("assets/removed.multi");
    std::fs::write(&removed_path, b"mesh").unwrap();
    let target_service = |target: ImportTarget| {
        let initialization = WorkerInitialization::new(
            "acacia-test-engine",
            target,
            vec![
                "acacia-core".to_owned(),
                crate::worker::test_importers::PACKAGE_MULTI_OUTPUT.to_owned(),
            ],
            Vec::new(),
        )
        .unwrap();
        ProjectImportService::fixture(
            &fixture.project_root,
            &fixture_worker_path(),
            &initialization,
            WorkerPoolConfig::default(),
        )
        .unwrap()
    };
    let first = target_service(fixture.target.clone());
    first.import_all().unwrap();
    let web = ImportTarget::standard("web", acacia_asset::ImportRole::Client).unwrap();
    let second = target_service(web.clone());
    second.import_all().unwrap();
    let before = ProjectImportStore::open(&fixture.project_root).unwrap();
    let registry = before.registry();
    let survivor = registry
        .lookup_by_path("assets/activation.txt")
        .unwrap()
        .id();
    let removed = registry
        .lookup_by_path("assets/removed.multi")
        .unwrap()
        .id();
    let child = registry
        .lookup_by_path("assets/removed.multi#material/0.acaciadata")
        .unwrap()
        .id();
    let original_survivor = before.read_output(&web, survivor).unwrap().unwrap();
    std::fs::remove_file(removed_path).unwrap();

    first.import_all().expect("prune all target records");
    let after = ProjectImportStore::open(&fixture.project_root).unwrap();
    assert!(after.registry().lookup(removed).is_none());
    assert!(after.registry().lookup(child).is_none());
    assert_eq!(
        after
            .registry()
            .lookup_by_path("assets/activation.txt")
            .unwrap()
            .id(),
        survivor
    );
    for target in [&fixture.target, &web] {
        let manifest = after.manifest(target).unwrap();
        assert!(manifest.output(removed).is_none());
        assert!(manifest.output(child).is_none());
        assert!(after.output_path(target, removed).unwrap().is_none());
        assert_eq!(
            after.read_output(target, survivor).unwrap().unwrap(),
            original_survivor
        );
    }
    assert!(
        before.read_output(&web, removed).unwrap().is_some(),
        "historical generations remain readable"
    );
}

#[test]
fn selected_import_does_not_prune_an_unrelated_deleted_source() {
    let fixture = ActivationFixture::new();
    let deleted = fixture
        .service
        .import_file(&fixture.source)
        .unwrap()
        .asset_id;
    let selected = fixture.project_root.join("assets/selected.txt");
    std::fs::write(&selected, b"selected").unwrap();
    std::fs::remove_file(&fixture.source).unwrap();
    fixture.service.import_file(&selected).unwrap();
    let after = ProjectImportStore::open(&fixture.project_root).unwrap();
    assert!(after.registry().lookup(deleted).is_some());
    assert!(after
        .manifest(&fixture.target)
        .unwrap()
        .output(deleted)
        .is_some());
}

#[test]
fn cancelled_full_import_rolls_back_pending_source_pruning() {
    let fixture = ActivationFixture::new();
    let (_, before) = fixture.import_bytes(b"keep until publication");
    std::fs::remove_file(&fixture.source).unwrap();
    let cancellation = ImportBatchCancellation::new();
    let mut callback = |event| {
        if matches!(event, ImportBatchProgress::Planned { .. }) {
            cancellation.cancel();
        }
    };
    let mut reporter =
        crate::pipeline::ImportBatchProgressReporter::new(&cancellation, &mut callback);
    let mut transaction = fixture.service.begin().unwrap();
    let result = transaction.import_all_with_progress(&mut reporter).unwrap();
    assert!(matches!(result, crate::pipeline::ImportBatchRun::Cancelled));
    drop(transaction);
    assert_eq!(
        ProjectImportStore::open(&fixture.project_root)
            .unwrap()
            .generation_sha256(),
        Some(&before)
    );
    fixture.service.import_all().unwrap();
    assert!(ProjectImportStore::open(&fixture.project_root)
        .unwrap()
        .registry()
        .all_entries()
        .is_empty());
}

#[test]
fn failed_full_import_rolls_back_pending_source_pruning() {
    let fixture = ActivationFixture::new();
    let (_, before) = fixture.import_bytes(b"keep on failure");
    std::fs::remove_file(&fixture.source).unwrap();
    std::fs::write(
        fixture.project_root.join("assets/broken.acaciadata"),
        b"not valid toml = [",
    )
    .unwrap();
    assert!(fixture.service.import_all().is_err());
    assert_eq!(
        ProjectImportStore::open(&fixture.project_root)
            .unwrap()
            .generation_sha256(),
        Some(&before)
    );
}

#[test]
fn deleted_dependency_rejects_full_import_without_publishing_pruning() {
    let fixture = ActivationFixture::new();
    for name in ["a-root.chain", "b-middle.chain", "c-leaf.chain"] {
        std::fs::write(fixture.project_root.join("assets").join(name), b"valid").unwrap();
    }
    let service = fixture_service_with_packages(
        &fixture.project_root,
        [crate::worker::test_importers::PACKAGE_DEPENDENCY_CHAIN],
        WorkerPoolConfig::default(),
    );
    service.import_all().unwrap();
    let before = ProjectImportStore::open(&fixture.project_root).unwrap();
    std::fs::remove_file(fixture.project_root.join("assets/c-leaf.chain")).unwrap();
    assert!(
        service.import_all().is_err(),
        "a surviving source must not retain a dangling dependency"
    );
    assert_eq!(
        ProjectImportStore::open(&fixture.project_root)
            .unwrap()
            .generation_sha256(),
        before.generation_sha256()
    );
}

#[test]
fn missing_populated_asset_root_does_not_recreate_or_prune_the_project() {
    let fixture = ActivationFixture::new();
    let (id, before) = fixture.import_bytes(b"keep when assets root is absent");
    std::fs::remove_dir_all(fixture.project_root.join("assets")).unwrap();
    for _ in 0..2 {
        let error = fixture.service.import_all().unwrap_err();
        assert!(error
            .to_string()
            .contains("restore the directory before importing"));
        assert!(!fixture.project_root.join("assets").exists());
        let store = ProjectImportStore::open(&fixture.project_root).unwrap();
        assert_eq!(store.generation_sha256(), Some(&before));
        assert!(store.registry().lookup(id).is_some());
        assert!(store
            .manifest(&fixture.target)
            .unwrap()
            .output(id)
            .is_some());
    }
}

#[test]
fn empty_project_can_create_its_missing_asset_root() {
    let fixture = ActivationFixture::new();
    std::fs::remove_dir_all(fixture.project_root.join("assets")).unwrap();
    assert!(fixture.service.import_all().unwrap().is_empty());
    assert!(fixture.project_root.join("assets").is_dir());
}

#[test]
fn full_import_preserves_non_assets_project_registry_entries() {
    let fixture = ActivationFixture::new();
    let mut seed = ProjectImportStore::begin_write(&fixture.project_root).unwrap();
    *seed.registry_mut() = AssetRegistry::from_toml(&format!(
        r#"schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "22222222-3333-4444-8555-666666666666"
path = "generated/config.bin"
key = "project://generated/config.bin"
type_name = "ConfigAsset"
"#
    ))
    .unwrap();
    seed.commit().unwrap();

    fixture.service.import_all().unwrap();
    let after = ProjectImportStore::open(&fixture.project_root).unwrap();
    assert!(
        after.registry().lookup_by_path("generated/config.bin").is_some(),
        "non-assets project entry must not be pruned as a deleted asset source"
    );
}

#[test]
fn full_import_preserves_builtin_registry_entries_under_an_assets_path() {
    let fixture = ActivationFixture::new();
    assert!(!fixture.project_root.join("assets/fallback.bin").exists());
    let mut seed = ProjectImportStore::begin_write(&fixture.project_root).unwrap();
    *seed.registry_mut() = AssetRegistry::from_toml(&format!(
        r#"schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "33333333-4444-4555-8666-777777777777"
path = "builtin://assets/fallback.bin"
key = "builtin://assets/fallback.bin"
type_name = "FallbackAsset"
"#
    ))
    .unwrap();
    seed.commit().unwrap();

    fixture.service.import_all().unwrap();
    let after = ProjectImportStore::open(&fixture.project_root).unwrap();
    let key = acacia_asset::AssetKey::builtin("assets/fallback.bin").unwrap();
    assert!(
        after.registry().lookup_by_key(&key).is_some(),
        "a builtin entry must not be pruned when the project has no file at its path"
    );
}
