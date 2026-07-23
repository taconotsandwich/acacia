#[test]
fn project_assets_ignore_noncanonical_manifest_path() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
    let asset_path = project_dir.join("assets/custom/player.txt");
    std::fs::write(&asset_path, "node_asset-v1").unwrap();
    register_project_asset(&mut state, "assets/custom/player.txt").unwrap();
    let registered = get_project_asset_by_path(&state, "assets/custom/player.txt")
        .unwrap()
        .unwrap();

    let asset_id: AssetId = registered.id.parse().unwrap();
    let target_key = acacia_asset::ImportTarget::default().cache_key();
    let output_path = project_dir
        .join(".acacia-cache/imports")
        .join(&target_key)
        .join(asset_id.to_string())
        .to_string_lossy()
        .to_string();
    let output = |output_hash: &str| ManifestOutput {
        asset_id,
        subasset: None,
        type_name: "TextAsset".to_string(),
        output_path: output_path.clone(),
        output_hash: output_hash.to_string(),
        dependencies: Vec::new(),
    };
    let mut noncanonical_manifest = ImportManifest::new();
    noncanonical_manifest
        .upsert(ImportRecord {
            source_path: "assets/custom/player.txt".to_string(),
            profile_name: target_key.clone(),
            importer_id: "copy".to_string(),
            algorithm_version: "v1".to_string(),
            input_fingerprint: "stale-fingerprint".to_string(),
            fingerprint_inputs: Vec::new(),
            dependency_snapshots: Vec::new(),
            outputs: vec![output("noncanonical-output")],
        })
        .unwrap();
    let mut imports_manifest = ImportManifest::new();
    imports_manifest
        .upsert(ImportRecord {
            source_path: "assets/custom/player.txt".to_string(),
            profile_name: target_key,
            importer_id: "copy".to_string(),
            algorithm_version: "v1".to_string(),
            input_fingerprint: input_fingerprint_for_source(&project_dir, &asset_path),
            fingerprint_inputs: Vec::new(),
            dependency_snapshots: Vec::new(),
            outputs: vec![output("canonical-output")],
        })
        .unwrap();
    std::fs::create_dir_all(project_dir.join(".acacia-cache/imports")).unwrap();
    std::fs::write(
        project_dir.join(".acacia-cache/import.manifest"),
        noncanonical_manifest.to_toml().unwrap(),
    )
    .unwrap();
    std::fs::write(
        project_dir.join(".acacia-cache/imports/import.manifest"),
        imports_manifest.to_toml().unwrap(),
    )
    .unwrap();

    refresh_project_assets(&mut state).unwrap();
    let asset = get_project_asset_by_path(&state, "assets/custom/player.txt")
        .unwrap()
        .unwrap();

    assert_eq!(asset.lifecycle_state, AssetLifecycleState::Imported);
}

#[cfg(unix)]
#[test]
fn import_project_asset_rejects_symlink_source_outside_project() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let outside = temp.path().join("outside.txt");
    std::fs::write(&outside, "outside").unwrap();
    std::os::unix::fs::symlink(&outside, project_dir.join("assets/outside-link.txt")).unwrap();

    let result = import_project_asset(&mut state, "assets/outside-link.txt", false);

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

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/multi.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "v1").unwrap();
    let primary_id = AssetId::new();
    let subasset_id = AssetId::new();
    let registry = registry_from_entries(vec![
        RegistryEntry {
            id: primary_id,
            path: "assets/custom/multi.txt".to_string(),
            key: AssetKey::project("assets/custom/multi.txt").ok(),
            type_name: Some("TextAsset".to_string()),
            labels: Vec::new(),
            file_id: None,
        },
        RegistryEntry {
            id: subasset_id,
            path: "assets/custom/multi.txt#child".to_string(),
            key: AssetKey::project("assets/custom/multi.txt#child").ok(),
            type_name: Some("SubAsset".to_string()),
            labels: Vec::new(),
            file_id: None,
        },
    ])
    .unwrap();
    write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
    let mut manifest = ImportManifest::new();
    manifest
        .upsert(ImportRecord {
            source_path: "assets/custom/multi.txt".to_string(),
            profile_name: acacia_asset::ImportTarget::default().cache_key(),
            importer_id: "copy".to_string(),
            algorithm_version: "v1".to_string(),
            input_fingerprint: "stale-fingerprint".to_string(),
            fingerprint_inputs: Vec::new(),
            dependency_snapshots: Vec::new(),
            outputs: [
                (primary_id, None, "TextAsset"),
                (subasset_id, Some("child".to_string()), "SubAsset"),
            ]
            .into_iter()
            .map(|(asset_id, subasset, type_name)| ManifestOutput {
                asset_id,
                subasset,
                type_name: type_name.to_string(),
                output_path: project_dir
                    .join(".acacia-cache/imports")
                    .join(acacia_asset::ImportTarget::default().cache_key())
                    .join(asset_id.to_string())
                    .to_string_lossy()
                    .to_string(),
                output_hash: "old-output".to_string(),
                dependencies: Vec::new(),
            })
            .collect(),
        })
        .unwrap();
    std::fs::create_dir_all(project_dir.join(".acacia-cache/imports")).unwrap();
    std::fs::write(
        project_dir.join(".acacia-cache/imports/import.manifest"),
        manifest.to_toml().unwrap(),
    )
    .unwrap();
    refresh_project_assets(&mut state).unwrap();

    let imported = reimport_stale_project_assets(&mut state).unwrap();

    assert_eq!(imported.len(), 1);
}

#[test]
fn project_assets_reject_unprefixed_paths() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::write(project_dir.join("assets/player.node_asset"), "node_asset").unwrap();

    assert!(matches!(
        register_project_asset(&mut state, "player.node_asset"),
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
}

#[test]
fn import_project_asset_supports_forced_importer_selection() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/forced.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "forced").unwrap();

    let outcome = import_project_asset_with_options(
        &mut state,
        "assets/custom/forced.txt",
        ProjectImportOptions::new(false).with_importer("copy"),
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
fn apply_background_import_outcome_preserves_undo_history() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/model.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "v1").unwrap();

    // A manual, user-invoked import registers the asset and clears history.
    let outcome = import_project_asset_with_options(
        &mut state,
        "assets/custom/model.txt",
        ProjectImportOptions::new(false).with_importer("copy"),
    )
    .unwrap();
    assert!(
        !state.snapshot().can_undo,
        "manual import clears the undo history"
    );

    // Build a non-empty undo history with an in-memory-only asset edit that adds
    // a phantom entry the on-disk registry does not know about.
    let mut edited = state.snapshot().assets;
    edited.push(AssetEntry::new(
        "phantom",
        "phantom.txt",
        "TextAsset",
        "assets/custom/phantom.txt",
    ));
    state.set_assets_dirty(edited);
    assert!(state.snapshot().can_undo, "the asset edit is undoable");

    // A background reimport completes; the shell tick applies the outcome. The
    // list is refreshed from the registry (the phantom is gone) but the undo
    // history survives.
    apply_background_import_outcome(&mut state, std::slice::from_ref(&outcome)).unwrap();

    let snapshot = state.snapshot();
    assert!(
        snapshot.can_undo,
        "background import must preserve the undo history"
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
            .console_entries
            .iter()
            .any(|entry| entry.source == "assets" && entry.message.contains("in the background")),
        "the background import logs a console entry"
    );
}

#[test]
fn import_project_asset_rejects_unsupported_extension_without_registry_entry() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/unsupported.binpack");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "unsupported").unwrap();

    let result = import_project_asset(&mut state, "assets/custom/unsupported.binpack", false);

    assert!(matches!(
        result,
        Err(EditorProjectError::AssetRegistry(
            acacia_asset::AssetRegistryError::Import(_)
        ))
    ));
    let registry = read_asset_registry(&project_dir.join("assets.registry")).unwrap();
    assert!(registry
        .lookup_by_path("assets/custom/unsupported.binpack")
        .is_none());
}

#[test]
fn project_open_ignores_malformed_noncanonical_manifest_path() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    scaffold::create_project(
        &project_dir,
        "sample-project",
        scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    std::fs::write(
        project_dir.join(".acacia-cache/import.manifest"),
        "not = [toml",
    )
    .unwrap();
    let mut state = EditorState::default();

    open_project_into_state(&mut state, &project_dir).unwrap();

    assert_eq!(state.snapshot().project_name, "sample-project");
}

#[test]
fn move_project_asset_moves_file_and_updates_registry() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
    std::fs::write(
        project_dir.join("assets/custom/player.node_asset"),
        "node_asset",
    )
    .unwrap();
    register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    move_project_asset(&mut state, &asset_id, "assets/custom/enemy.node_asset").unwrap();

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
    open_project_into_state(&mut reopened, &project_dir).unwrap();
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

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/multi.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "multi").unwrap();
    let primary_id = AssetId::new();
    let subasset_id = AssetId::new();
    let registry = registry_from_entries(vec![
        RegistryEntry {
            id: primary_id,
            path: "assets/custom/multi.txt".to_string(),
            key: AssetKey::project("assets/custom/multi.txt").ok(),
            type_name: Some("TextAsset".to_string()),
            labels: Vec::new(),
            file_id: None,
        },
        RegistryEntry {
            id: subasset_id,
            path: "assets/custom/multi.txt#child".to_string(),
            key: AssetKey::project("assets/custom/multi.txt#child").ok(),
            type_name: Some("GeneratedTextAsset".to_string()),
            labels: Vec::new(),
            file_id: None,
        },
    ])
    .unwrap();
    write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
    refresh_project_assets(&mut state).unwrap();

    move_project_asset_journaled(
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

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
    std::fs::write(
        project_dir.join("assets/custom/player.node_asset"),
        "node_asset",
    )
    .unwrap();
    register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    move_project_asset(&mut state, &asset_id, "assets/new-folder/enemy.node_asset").unwrap();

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

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
    std::fs::write(
        project_dir.join("assets/custom/player.node_asset"),
        "player",
    )
    .unwrap();
    std::fs::write(project_dir.join("assets/custom/enemy.node_asset"), "enemy").unwrap();
    register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
    register_project_asset(&mut state, "assets/custom/enemy.node_asset").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    let result = move_project_asset(&mut state, &asset_id, "assets/custom/enemy.node_asset");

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

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
    std::fs::write(
        project_dir.join("assets/custom/player.node_asset"),
        "node_asset",
    )
    .unwrap();
    register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    rename_project_asset(&mut state, &asset_id, "hero.node_asset").unwrap();

    assert!(project_dir.join("assets/custom/hero.node_asset").exists());
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/hero.node_asset"));
}
