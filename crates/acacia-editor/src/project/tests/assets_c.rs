#[test]
fn save_project_world_persists_node_edits() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let root_id = state.snapshot().nodes[0].id.clone();
    state.select_node(&root_id);
    state.rename_selected_node("Player").unwrap();
    save_project_world_from_state(&mut state).unwrap();

    let mut reopened = EditorState::default();
    open_project_into_state(&mut reopened, &project_dir).unwrap();

    assert_eq!(reopened.snapshot().nodes[0].name, "Player");
}

#[test]
fn save_project_world_rejects_missing_roots() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    state.set_nodes(vec![]);
    let result = save_project_world_from_state(&mut state);

    assert!(matches!(
        result,
        Err(EditorProjectError::State(
            EditorStateError::InvalidRootCount(0)
        ))
    ));
}

#[test]
fn save_project_world_rejects_escaped_world_document_path() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let header = NodeHeader {
        id: Uuid::new_v4(),
        name: "Escaped World".to_string(),
        format_version: 1,
        settings: NodeSettings::default(),
    };
    state.set_world_document("../outside.acacia", &header);
    let result = save_project_world_from_state(&mut state);

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidProjectRelativePath(_))
    ));
    assert!(!temp.path().join("outside.acacia").exists());
}

#[cfg(unix)]
#[test]
fn save_project_world_rejects_symlink_world_document_path() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let outside_world = temp.path().join("outside.acacia");
    std::fs::write(&outside_world, "outside").unwrap();
    std::os::unix::fs::symlink(
        &outside_world,
        project_dir.join("assets/worlds/outside-link.acacia"),
    )
    .unwrap();
    let header = NodeHeader {
        id: Uuid::new_v4(),
        name: "Escaped World".to_string(),
        format_version: 1,
        settings: NodeSettings::default(),
    };
    state.set_world_document("assets/worlds/outside-link.acacia", &header);
    let result = save_project_world_from_state(&mut state);

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidProjectRelativePath(_))
    ));
    assert_eq!(std::fs::read_to_string(outside_world).unwrap(), "outside");
}

#[test]
fn register_refresh_and_delete_project_asset_update_registry() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
    let registered = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap();

    let mut reopened = EditorState::default();
    open_project_into_state(&mut reopened, &project_dir).unwrap();
    assert!(reopened
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/player.node_asset"));

    delete_project_asset(&mut reopened, &registered.id).unwrap();
    refresh_project_assets(&mut reopened).unwrap();

    assert!(!reopened
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/player.node_asset"));
}

#[test]
fn refresh_project_assets_registers_node_sources_with_canonical_type() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/node-assets")).unwrap();
    std::fs::write(
        project_dir.join("assets/node-assets/card.acacia"),
        "[node_file]\nid = \"11111111-1111-4111-8111-111111111111\"\nname = \"Card\"\nformat_version = 1\n",
    )
    .unwrap();

    refresh_project_assets(&mut state).unwrap();

    let registry = read_asset_registry(&project_dir.join("assets.registry")).unwrap();
    let entry = registry
        .lookup_by_path("assets/node-assets/card.acacia")
        .expect("Node asset is registered");
    assert_eq!(entry.type_name(), "Node");
    let asset = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == "assets/node-assets/card.acacia")
        .expect("Node asset appears in the browser");
    assert_eq!(asset.kind, "Node");
}

#[test]
fn refresh_project_assets_skips_generated_and_hidden_source_dirs() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, Some("2d-minimal".to_string())).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/scripts/obj")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/scripts/bin")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/scripts/.cache")).unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/Visible.cs"),
        "class Visible {}",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/obj/Generated.cs"),
        "class Generated {}",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/bin/Built.cs"),
        "class Built {}",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/.cache/Hidden.cs"),
        "class Hidden {}",
    )
    .unwrap();

    refresh_project_assets(&mut state).unwrap();

    let asset_paths = state
        .snapshot()
        .assets
        .into_iter()
        .map(|asset| asset.path)
        .collect::<Vec<_>>();
    assert!(asset_paths.contains(&"assets/scripts/Visible.cs".to_string()));
    assert!(!asset_paths.contains(&"assets/scripts/obj/Generated.cs".to_string()));
    assert!(!asset_paths.contains(&"assets/scripts/bin/Built.cs".to_string()));
    assert!(!asset_paths.contains(&"assets/scripts/.cache/Hidden.cs".to_string()));
}

#[test]
fn register_project_asset_rejects_outside_paths() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let result = register_project_asset(&mut state, "../outside.asset");

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
}

#[test]
fn register_project_asset_rejects_registry_unreadable_paths() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();

    assert!(matches!(
        register_project_asset(&mut state, "assets/.."),
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
    assert!(matches!(
        register_project_asset(&mut state, "bad\u{7}path.asset"),
        Err(EditorProjectError::InvalidAssetPath(_))
    ));

    let mut reopened = EditorState::default();
    open_project_into_state(&mut reopened, &project_dir).unwrap();
}

#[test]
fn register_project_asset_normalizes_dot_prefixes_without_escape() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    register_project_asset(&mut state, ".//assets/foo.png").unwrap();
    register_project_asset(&mut state, ".///assets/bar.png").unwrap();
    let snapshot = state.snapshot();

    assert!(snapshot
        .assets
        .iter()
        .any(|asset| asset.path == "assets/foo.png"));
    assert!(snapshot
        .assets
        .iter()
        .any(|asset| asset.path == "assets/bar.png"));
    assert!(!snapshot
        .assets
        .iter()
        .any(|asset| asset.path.starts_with('/')));
}

#[test]
fn register_project_asset_rejects_absolute_like_prefixes() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();

    assert!(matches!(
        register_project_asset(&mut state, "/tmp/foo.png"),
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
    assert!(matches!(
        register_project_asset(&mut state, "C:/foo.png"),
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
}

#[test]
fn delete_selected_project_asset_clears_stale_selection_status() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    state.select_asset(&asset_id);
    delete_project_asset(&mut state, &asset_id).unwrap();
    let snapshot = state.snapshot();

    assert!(snapshot.selected_asset_id.is_empty());
    assert_eq!(snapshot.viewport_status, "Asset selection cleared.");
}

#[test]
fn get_project_asset_by_path_uses_normalized_registry_path() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    register_project_asset(&mut state, ".//assets/custom/player.node_asset").unwrap();
    let asset = get_project_asset_by_path(&state, "assets/custom/player.node_asset")
        .unwrap()
        .unwrap();

    assert_eq!(asset.path, "assets/custom/player.node_asset");
    assert_eq!(asset.name, "player.node_asset");
}

#[test]
fn project_assets_report_import_lifecycle_state() {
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
    assert_eq!(registered.lifecycle_state, AssetLifecycleState::Registered);
    assert!(registered.inspector_fields.iter().any(|field| {
        field.group == "Import" && field.name == "State" && field.value == "Registered"
    }));

    let mut manifest = ImportManifest::new();
    let asset_id = registered.id.parse().unwrap();
    let target = acacia_asset::ImportTarget::default();
    let cache_root = acacia_asset::project_import_cache_dir(&project_dir);
    let output_path = acacia_asset::target_cache_dir(&cache_root, &target)
        .join(format!("{asset_id}.asset"));
    std::fs::create_dir_all(output_path.parent().unwrap()).unwrap();
    std::fs::write(&output_path, "node_asset-v1").unwrap();
    manifest
        .upsert(ImportRecord {
            source_path: "assets/custom/player.txt".to_string(),
            importer_id: "copy".to_string(),
            algorithm_version: "v1".to_string(),
            input_fingerprint: input_fingerprint_for_source(&project_dir, &asset_path),
            fingerprint_inputs: Vec::new(),
            dependency_snapshots: Vec::new(),
            outputs: vec![ManifestOutput {
                asset_id,
                subasset: None,
                type_name: "TextAsset".to_string(),
                output_path: output_path.to_string_lossy().to_string(),
                output_hash: acacia_asset::hash_file(&output_path).unwrap(),
                dependencies: Vec::new(),
            }],
        })
        .unwrap();
    let manifest_path = acacia_asset::target_import_manifest_path(&cache_root, &target);
    std::fs::write(
        manifest_path,
        manifest.to_toml().unwrap(),
    )
    .unwrap();

    refresh_project_assets(&mut state).unwrap();
    let imported = get_project_asset_by_path(&state, "assets/custom/player.txt")
        .unwrap()
        .unwrap();
    assert_eq!(imported.lifecycle_state, AssetLifecycleState::Imported);

    std::fs::write(&output_path, "tampered-cache").unwrap();
    refresh_project_assets(&mut state).unwrap();
    let tampered = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .unwrap();
    assert_eq!(
        tampered.lifecycle_state,
        AssetLifecycleState::ImportStale
    );
    std::fs::write(&output_path, "node_asset-v1").unwrap();
    refresh_project_assets(&mut state).unwrap();
    let repaired = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .unwrap();
    assert_eq!(repaired.lifecycle_state, AssetLifecycleState::Imported);

    std::fs::write(&asset_path, "node_asset-changed").unwrap();
    let mut reopened = EditorState::default();
    open_project_into_state(&mut reopened, &project_dir).unwrap();
    let fast_loaded = get_project_asset_by_path(&reopened, "assets/custom/player.txt")
        .unwrap()
        .unwrap();
    assert_eq!(fast_loaded.lifecycle_state, AssetLifecycleState::Imported);

    refresh_project_assets(&mut state).unwrap();
    let stale = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .unwrap()
        .clone();
    assert_eq!(stale.lifecycle_state, AssetLifecycleState::ImportStale);

    std::fs::remove_file(asset_path).unwrap();
    refresh_project_assets(&mut state).unwrap();
    let missing = get_project_asset_by_path(&state, "assets/custom/player.txt")
        .unwrap()
        .unwrap();
    assert_eq!(missing.lifecycle_state, AssetLifecycleState::SourceMissing);
}
