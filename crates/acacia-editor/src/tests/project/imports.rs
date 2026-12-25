#[cfg(unix)]
#[test]
fn import_project_asset_rejects_symlink_source_outside_project() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let outside = temp.path().join("outside.txt");
    std::fs::write(&outside, "outside").unwrap();
    std::os::unix::fs::symlink(&outside, project_dir.join("assets/outside-link.txt")).unwrap();

    let result = import_project_asset(&service, &mut state, "assets/outside-link.txt", false);

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
}

#[test]
fn reimport_stale_project_assets_deduplicates_subasset_sources() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/multi.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "v1").unwrap();
    let mut registry = AssetRegistry::new();
    let catalog = test_importer_catalog("copy", "txt", ImportStage::Source);
    let primary_id = catalog
        .register_imported_source(&mut registry, "assets/custom/multi.txt", "acacia.loader.text")
        .unwrap();
    let subasset_id = registry
        .register_generated_subasset(primary_id, "child", "SubAsset")
        .unwrap();
    write_test_registry(&project_dir, &registry);
    let target = acacia_asset::ImportTarget::default();
    publish_test_import_record(
        &project_dir,
        &target,
        ImportRecord {
            action: test_import_action(
                primary_id,
                "assets/custom/multi.txt",
                acacia_asset::hash_bytes(b"stale-action"),
                target.clone(),
                Vec::new(),
            ),
            outputs: [
                (primary_id, None, "acacia.loader.text"),
                (subasset_id, Some("child".to_string()), "SubAsset"),
            ]
            .into_iter()
            .map(|(asset_id, subasset, type_name)| ManifestOutput {
                asset_id,
                subasset,
                type_name: type_name.to_string(),
                object_sha256: acacia_asset::hash_bytes(b"unprepared-test-output"),
                dependencies: Vec::new(),
            })
            .collect(),
        },
        &[("primary.bin", b"old-primary"), ("child.bin", b"old-child")],
    );
    refresh_project_assets(&service, &mut state).unwrap();

    let (_, imported) = reimport_stale_project_assets(&service, &mut state).unwrap();

    assert_eq!(imported, vec![primary_id]);
}

#[test]
fn atomic_source_batch_resolves_suppressed_claimed_selection_from_published_registry() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, project_service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    drop(project_service);
    let worker = crate::project::asset_lifecycle::fixture_worker_executable();
    let target = ImportTarget::default();
    let initialization = acacia_import_protocol::WorkerInitialization::new(
        "acacia-test-engine",
        target.clone(),
        vec![
            "acacia-core".to_string(),
            "acacia-test-import-selection-graph".to_string(),
        ],
        Vec::new(),
    )
    .unwrap();
    let service = acacia_import::start_project_import_service_fixture(
        &project_dir,
        &worker,
        &initialization,
        acacia_import::WorkerPoolConfig::default(),
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/owner.selectowner"),
        b"claim shared",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/consumer.selectconsumer"),
        b"consume shared",
    )
    .unwrap();
    let shared_path = project_dir.join("assets/shared.txt");
    std::fs::write(&shared_path, b"shared").unwrap();
    service.import_all().unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let baseline = acacia_asset::ProjectImportStore::open(&project_dir).unwrap();
    let shared_id = baseline
        .registry()
        .lookup_by_path("assets/shared.txt")
        .expect("claimed candidate remains registered")
        .id();
    let shared_key = acacia_asset::AssetKey::project("assets/shared.txt").unwrap();
    assert!(baseline
        .manifest(&target)
        .expect("published target manifest")
        .get(&shared_key)
        .is_none());

    let mut edited = state.snapshot().assets.to_vec();
    edited.push(AssetEntry::new(
        "phantom",
        "phantom.txt",
        "acacia.loader.text",
        "assets/phantom.txt",
    ));
    state.set_assets_dirty(edited);
    std::fs::write(&shared_path, b"changed shared").unwrap();

    let (_, imported) =
        import_project_asset_sources(&service, &mut state, &["assets/shared.txt".to_string()], true)
            .unwrap();

    assert_eq!(imported, vec![shared_id]);
    let snapshot = state.snapshot();
    assert!(!snapshot.assets.iter().any(|asset| asset.id == "phantom"));
    assert!(snapshot.assets.iter().any(|asset| asset.id == shared_id.to_string()));
}

#[test]
fn project_assets_reject_unprefixed_paths() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::write(project_dir.join("assets/player.node_asset"), "node_asset").unwrap();

    assert!(matches!(
        register_project_asset(&service, &mut state, "player.node_asset"),
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
}

#[test]
fn import_project_asset_uses_registry_catalog_owner() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/forced.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "forced").unwrap();

    let outcome = import_project_asset_with_options(
        &service,
        &mut state,
        "assets/custom/forced.txt",
        ProjectImportOptions::new(false),
    )
    .unwrap();

    assert_eq!(outcome.importer_id, "copy");
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/forced.txt"
            && asset.lifecycle_state == AssetLifecycleState::Imported));
}

#[test]
fn apply_background_import_outcome_loads_current_generation_and_keeps_the_steps_it_leaves_valid() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/model.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "v1").unwrap();

    // A manual, user-invoked import registers the asset and clears history.
    let outcome = import_project_asset_with_options(
        &service,
        &mut state,
        "assets/custom/model.txt",
        ProjectImportOptions::new(false),
    )
    .unwrap();
    let generation_one = acacia_asset::ProjectImportStore::open(&project_dir)
        .unwrap()
        .generation_sha256()
        .cloned()
        .expect("first import publishes a generation");
    assert!(
        !state.snapshot().can_undo,
        "manual import clears the undo history"
    );

    let second_path = project_dir.join("assets/custom/second.txt");
    std::fs::write(&second_path, "v2").unwrap();
    import_project_asset_with_options(
        &service,
        &mut state,
        "assets/custom/second.txt",
        ProjectImportOptions::new(false),
    )
    .unwrap();
    let generation_two = acacia_asset::ProjectImportStore::open(&project_dir)
        .unwrap()
        .generation_sha256()
        .cloned()
        .expect("second import publishes a generation");
    assert_ne!(generation_one, generation_two);
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/second.txt"));

    // Build a non-empty undo history with an in-memory-only asset edit that adds
    // a phantom entry the on-disk registry does not know about.
    let mut edited = state.snapshot().assets.to_vec();
    edited.push(AssetEntry::new(
        "phantom",
        "phantom.txt",
        "acacia.loader.text",
        "assets/custom/phantom.txt",
    ));
    state.set_assets_dirty(edited);
    assert!(state.snapshot().can_undo, "the asset edit is undoable");
    state.create_node();
    let nodes = state.snapshot().nodes.len();

    // A delayed shell tick applies generation one after generation two already
    // became HEAD. The list keeps generation two's second asset and removes
    // the phantom. The node edit survives; the asset edit, which would put
    // back the replaced phantom row, does not.
    apply_background_import_outcome(
        &service,
        &mut state,
        std::slice::from_ref(&outcome),
        &generation_one,
        None,
    )
    .unwrap();

    let snapshot = state.snapshot();
    assert!(
        snapshot.can_undo,
        "background import must keep the node edit"
    );
    assert!(
        !snapshot.assets.iter().any(|asset| asset.id == "phantom"),
        "the asset list is refreshed from the authoritative registry"
    );
    assert!(snapshot
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/model.txt"));
    assert!(
        snapshot
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/second.txt"),
        "a delayed completion must retain the current registry"
    );
    assert_eq!(
        acacia_asset::ProjectImportStore::open(&project_dir)
            .unwrap()
            .generation_sha256(),
        Some(&generation_two),
        "a delayed completion must not repoint project HEAD"
    );
    assert!(
        snapshot
            .console_entries
            .iter()
            .any(|entry| entry.source == "assets" && entry.message.contains("in the background")),
        "the background import logs a console entry"
    );
    state.undo().unwrap();
    assert_eq!(state.snapshot().nodes.len(), nodes - 1);
    assert!(
        !state.snapshot().can_undo,
        "the asset edit would restore rows the import replaced"
    );
}

#[test]
fn import_project_asset_rejects_unsupported_extension_without_registry_entry() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/unsupported.binpack");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "unsupported").unwrap();

    let result = import_project_asset(
        &service,
        &mut state,
        "assets/custom/unsupported.binpack",
        false,
    );

    let Err(EditorProjectError::Import(failure)) = result else {
        panic!("unsupported extension must return a structured import failure");
    };
    assert_eq!(
        failure.phase(),
        acacia_import::ImportFailurePhase::Preparation
    );
    assert_eq!(
        failure.kind(),
        acacia_import::ImportFailureKind::InvalidInput
    );
    let acacia_import::ImportFailureContext::Source {
        source_key,
        importer_id,
        ..
    } = failure.context()
    else {
        panic!("single-file import failure must retain source context");
    };
    assert!(source_key.is_none());
    assert!(importer_id.is_none());
    let registry = read_test_registry(&project_dir);
    assert!(registry
        .lookup_by_path("assets/custom/unsupported.binpack")
        .is_none());
}

#[test]
fn move_project_asset_moves_file_and_updates_registry() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
    std::fs::write(
        project_dir.join("assets/custom/player.node_asset"),
        "node_asset",
    )
    .unwrap();
    register_project_asset(&service, &mut state, "assets/custom/player.node_asset").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    move_project_asset_journaled(
        &service,
        &mut state,
        &asset_id,
        "assets/custom/enemy.node_asset",
    )
    .unwrap();

    assert!(!project_dir.join("assets/custom/player.node_asset").exists());
    assert_eq!(
        std::fs::read_to_string(project_dir.join("assets/custom/enemy.node_asset")).unwrap(),
        "node_asset"
    );
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/enemy.node_asset"));

    let mut reopened = EditorState::default();
    open_project_into_state(&mut reopened, &project_dir, None).unwrap();
    assert!(reopened
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/enemy.node_asset"));
}

#[test]
fn move_project_asset_updates_same_source_subassets() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/multi.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "multi").unwrap();
    let mut registry = AssetRegistry::new();
    let catalog = test_importer_catalog("copy", "txt", ImportStage::Source);
    let primary_id = catalog
        .register_imported_source(&mut registry, "assets/custom/multi.txt", "acacia.loader.text")
        .unwrap();
    registry
        .register_generated_subasset(primary_id, "child", "GeneratedText")
        .unwrap();
    write_test_registry(&project_dir, &registry);
    refresh_project_assets(&service, &mut state).unwrap();

    move_project_asset_journaled(
        &service,
        &mut state,
        &primary_id.to_string(),
        "assets/custom/renamed.txt",
    )
    .unwrap();

    assert!(!project_dir.join("assets/custom/multi.txt").exists());
    assert_eq!(
        std::fs::read_to_string(project_dir.join("assets/custom/renamed.txt")).unwrap(),
        "multi"
    );
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/renamed.txt"));
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/renamed.txt#child"));
    assert!(!state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/multi.txt#child"));
}

#[test]
fn move_project_asset_creates_missing_target_folders() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
    std::fs::write(
        project_dir.join("assets/custom/player.node_asset"),
        "node_asset",
    )
    .unwrap();
    register_project_asset(&service, &mut state, "assets/custom/player.node_asset").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    move_project_asset_journaled(
        &service,
        &mut state,
        &asset_id,
        "assets/new-folder/enemy.node_asset",
    )
    .unwrap();

    assert!(!project_dir.join("assets/custom/player.node_asset").exists());
    assert_eq!(
        std::fs::read_to_string(project_dir.join("assets/new-folder/enemy.node_asset")).unwrap(),
        "node_asset"
    );
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/new-folder/enemy.node_asset"));
}

#[test]
fn move_project_asset_rejects_duplicate_target() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
    std::fs::write(
        project_dir.join("assets/custom/player.node_asset"),
        "player",
    )
    .unwrap();
    std::fs::write(project_dir.join("assets/custom/enemy.node_asset"), "enemy").unwrap();
    register_project_asset(&service, &mut state, "assets/custom/player.node_asset").unwrap();
    register_project_asset(&service, &mut state, "assets/custom/enemy.node_asset").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    let result = move_project_asset_journaled(
        &service,
        &mut state,
        &asset_id,
        "assets/custom/enemy.node_asset",
    );

    assert!(matches!(
        result,
        Err(EditorProjectError::AssetPathExists(_))
    ));
    assert_eq!(
        std::fs::read_to_string(project_dir.join("assets/custom/player.node_asset")).unwrap(),
        "player"
    );
}

#[test]
fn asset_file_move_batch_rolls_back_completed_moves_on_failure() {
    let temp = tempfile::tempdir().unwrap();
    let first_source = temp.path().join("first.txt");
    let first_target = temp.path().join("moved/first.txt");
    let second_source = temp.path().join("second.txt");
    let second_target = temp.path().join("existing.txt");
    std::fs::write(&first_source, "first").unwrap();
    std::fs::write(&second_source, "second").unwrap();
    std::fs::write(&second_target, "existing").unwrap();

    let result = apply_asset_file_moves([
        AssetFileMove {
            from: first_source.clone(),
            to: first_target.clone(),
        },
        AssetFileMove {
            from: second_source.clone(),
            to: second_target.clone(),
        },
    ]);

    assert!(matches!(
        result,
        Err(EditorProjectError::AssetPathExists(_))
    ));
    assert_eq!(std::fs::read_to_string(&first_source).unwrap(), "first");
    assert!(!first_target.exists());
    assert_eq!(std::fs::read_to_string(&second_source).unwrap(), "second");
    assert_eq!(std::fs::read_to_string(&second_target).unwrap(), "existing");
}

#[test]
fn rename_project_asset_keeps_parent_folder() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
    std::fs::write(
        project_dir.join("assets/custom/player.node_asset"),
        "node_asset",
    )
    .unwrap();
    register_project_asset(&service, &mut state, "assets/custom/player.node_asset").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    rename_project_asset_journaled(&service, &mut state, &asset_id, "hero.node_asset").unwrap();

    assert!(project_dir.join("assets/custom/hero.node_asset").exists());
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/hero.node_asset"));
}
