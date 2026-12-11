#[test]
fn prepare_editor_target_reconciles_new_deleted_and_stale_sources_incrementally() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project root");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create asset directory");
    let first_source = asset_dir.join("first.txt");
    std::fs::write(&first_source, b"first-v1").expect("write first source");

    let target = ImportTarget::editor();
    let initialization = WorkerInitialization::new(
        "acacia-test-engine",
        target.clone(),
        vec!["acacia-core".to_owned()],
        Vec::new(),
    )
    .expect("fixture initialization");
    let service = ProjectImportService::fixture(
        &project_root,
        &fixture_worker_path(),
        &initialization,
        WorkerPoolConfig::default(),
    )
    .expect("start editor import service");

    assert_eq!(
        service.prepare_editor_target().expect("first import"),
        crate::EditorTargetHeal::FirstImport { imported: 1 }
    );
    let first_store = ProjectImportStore::open(&project_root).expect("open store after first import");
    let first_id = first_store
        .registry()
        .lookup_by_path("assets/first.txt")
        .expect("first asset registered")
        .id();
    let first_generation = first_store.generation_sha256().cloned();
    assert_eq!(
        first_store.read_output(&target, first_id).unwrap().as_deref(),
        Some(b"first-v1".as_slice())
    );
    drop(first_store);

    // Clean run performs no import batch and leaves HEAD unchanged.
    let mut clean_events = Vec::new();
    assert_eq!(
        service
            .prepare_editor_target_with_progress(|event| clean_events.push(event))
            .expect("clean prepare"),
        crate::EditorTargetHeal::AlreadyImported
    );
    assert_eq!(clean_events, vec![crate::EditorTargetPreparationProgress::Checking]);
    assert_eq!(
        ProjectImportStore::open(&project_root)
            .expect("open store after clean prepare")
            .generation_sha256(),
        first_generation.as_ref()
    );

    // Adding a new source imports only the new file.
    let second_source = asset_dir.join("second.txt");
    std::fs::write(&second_source, b"second-v1").expect("write second source");
    assert_eq!(
        service.prepare_editor_target().expect("prepare new source"),
        crate::EditorTargetHeal::RefreshedStale { imported: 1 }
    );
    let after_add = ProjectImportStore::open(&project_root).expect("open store after add");
    let second_id = after_add
        .registry()
        .lookup_by_path("assets/second.txt")
        .expect("second asset registered")
        .id();
    assert_eq!(
        after_add.read_output(&target, second_id).unwrap().as_deref(),
        Some(b"second-v1".as_slice())
    );
    drop(after_add);
    assert_eq!(
        service.prepare_editor_target().expect("clean after add"),
        crate::EditorTargetHeal::AlreadyImported
    );

    // Modifying an existing source reimports only that stale source.
    std::fs::write(&first_source, b"first-v2").expect("modify first source");
    assert_eq!(
        service.prepare_editor_target().expect("prepare stale source"),
        crate::EditorTargetHeal::RefreshedStale { imported: 1 }
    );
    let after_modify = ProjectImportStore::open(&project_root).expect("open store after modify");
    assert_eq!(
        after_modify.read_output(&target, first_id).unwrap().as_deref(),
        Some(b"first-v2".as_slice())
    );
    assert_eq!(
        after_modify.read_output(&target, second_id).unwrap().as_deref(),
        Some(b"second-v1".as_slice())
    );
    drop(after_modify);

    // Deleting a source prunes it from both registry and manifest.
    std::fs::remove_file(&second_source).expect("remove second source");
    assert_eq!(
        service.prepare_editor_target().expect("prepare deleted source"),
        crate::EditorTargetHeal::RefreshedStale { imported: 0 }
    );
    let after_delete = ProjectImportStore::open(&project_root).expect("open store after delete");
    assert!(after_delete.registry().lookup_by_path("assets/second.txt").is_none());
    assert!(after_delete.manifest(&target).expect("editor manifest").output(second_id).is_none());
    assert_eq!(
        after_delete.read_output(&target, first_id).unwrap().as_deref(),
        Some(b"first-v2".as_slice())
    );
    let generation_after_delete = after_delete.generation_sha256().cloned();
    drop(after_delete);
    assert_eq!(
        service.prepare_editor_target().expect("clean after delete"),
        crate::EditorTargetHeal::AlreadyImported
    );
    assert_eq!(
        ProjectImportStore::open(&project_root)
            .expect("open store after clean delete check")
            .generation_sha256(),
        generation_after_delete.as_ref()
    );

    // An authored-only registry entry with no importer and no file on disk is
    // not a deleted import and must stay untouched when the target is current.
    let mut write = ProjectImportStore::begin_write(&project_root).expect("begin authored write");
    write
        .registry_mut()
        .register_authored_source("assets/custom/player.node_asset", "acacia.node.file")
        .expect("register authored source");
    let authored_generation = write.commit().expect("commit authored source").generation_sha256().cloned();
    assert_eq!(
        service.prepare_editor_target().expect("clean with authored-only entry"),
        crate::EditorTargetHeal::AlreadyImported
    );
    let after_authored = ProjectImportStore::open(&project_root).expect("open store after authored check");
    assert_eq!(after_authored.generation_sha256(), authored_generation.as_ref());
    assert!(
        after_authored
            .registry()
            .lookup_by_path("assets/custom/player.node_asset")
            .is_some()
    );
}

#[test]
fn prepare_editor_target_handles_empty_other_target_baseline_and_rejection() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project root");
    let editor_target = ImportTarget::editor();
    let editor_init = WorkerInitialization::new(
        "acacia-test-engine",
        editor_target.clone(),
        vec!["acacia-core".to_owned()],
        Vec::new(),
    )
    .expect("editor fixture initialization");
    let editor_service = ProjectImportService::fixture(
        &project_root,
        &fixture_worker_path(),
        &editor_init,
        WorkerPoolConfig::default(),
    )
    .expect("start editor service");

    // A project with no assets directory commits an empty editor manifest.
    assert_eq!(
        editor_service.prepare_editor_target().expect("empty first import"),
        crate::EditorTargetHeal::FirstImport { imported: 0 }
    );
    let empty_store = ProjectImportStore::open(&project_root).expect("open empty store");
    assert!(empty_store.manifest(&editor_target).is_some());
    assert_eq!(empty_store.manifest(&editor_target).unwrap().len(), 0);
    drop(empty_store);
    assert_eq!(
        editor_service.prepare_editor_target().expect("already imported empty"),
        crate::EditorTargetHeal::AlreadyImported
    );

    // Other-target-only store heals with ImportedForOtherTargetsOnly.
    let other_project = tempfile::tempdir().expect("other-target tempdir");
    let other_root = other_project.path().canonicalize().expect("canonical other root");
    std::fs::create_dir(other_root.join("assets")).expect("create assets");
    std::fs::write(other_root.join("assets/note.txt"), b"client-and-editor").expect("write note");
    let client_target = ImportTarget::standard("linux", acacia_asset::ImportRole::Client).expect("client target");
    let client_init = WorkerInitialization::new(
        "acacia-test-engine",
        client_target.clone(),
        vec!["acacia-core".to_owned()],
        Vec::new(),
    )
    .expect("client fixture initialization");
    let client_service = ProjectImportService::fixture(
        &other_root,
        &fixture_worker_path(),
        &client_init,
        WorkerPoolConfig::default(),
    )
    .expect("start client service");
    client_service.import_all().expect("import client target");
    assert_eq!(
        client_service
            .prepare_editor_target()
            .expect_err("non-editor service must be rejected")
            .kind(),
        ImportFailureKind::InvalidInput
    );

    let other_editor = ProjectImportService::fixture(
        &other_root,
        &fixture_worker_path(),
        &editor_init,
        WorkerPoolConfig::default(),
    )
    .expect("start editor service for other-target project");
    let mut progress_reasons = Vec::new();
    assert_eq!(
        other_editor
            .prepare_editor_target_with_progress(|event| {
                if let crate::EditorTargetPreparationProgress::Importing(reason) = event {
                    progress_reasons.push(reason);
                }
            })
            .expect("heal editor target alongside client target"),
        crate::EditorTargetHeal::ImportedForOtherTargetsOnly { imported: 1 }
    );
    assert_eq!(
        progress_reasons,
        vec![crate::EditorTargetImportReason::ImportedForOtherTargetsOnly]
    );
    let healed = ProjectImportStore::open(&other_root).expect("open healed store");
    assert!(healed.manifest(&client_target).is_some());
    assert!(healed.manifest(&editor_target).is_some());
    drop(healed);

    // Baseline-only store heals with FirstImportOnThisMachine.
    ProjectImportStore::publish_baseline(&other_root).expect("publish baseline");
    std::fs::remove_dir_all(other_root.join("caches")).expect("remove local caches");
    assert_eq!(
        other_editor.prepare_editor_target().expect("heal from baseline"),
        crate::EditorTargetHeal::FirstImportOnThisMachine { imported: 1 }
    );
    assert!(!ProjectImportStore::open(&other_root).unwrap().is_baseline());

    // Pre-cancelled preparation fails with Canceled.
    let flag = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let cancelled = ImportBatchCancellation::from_flag(flag);
    assert_eq!(
        other_editor
            .prepare_editor_target_with_cancellation(&cancelled, |_| {})
            .expect_err("cancelled preparation must fail")
            .kind(),
        ImportFailureKind::Canceled
    );
}
