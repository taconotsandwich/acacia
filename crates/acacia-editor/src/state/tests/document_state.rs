use super::*;

fn write_fragment_manifest(
    cache_dir: &std::path::Path,
    asset_id: acacia_core::AssetId,
    output_path: &std::path::Path,
) {
    let target = acacia_asset::ImportTarget::default();
    let mut manifest = acacia_asset::ImportManifest::new();
    manifest
        .upsert(acacia_asset::ImportRecord {
            source_path: "assets/hero.glb".to_string(),
            importer_id: "test.model".to_string(),
            algorithm_version: "1".to_string(),
            input_fingerprint: "test-fingerprint".to_string(),
            fingerprint_inputs: Vec::new(),
            dependency_snapshots: Vec::new(),
            outputs: vec![acacia_asset::ManifestOutput {
                asset_id,
                subasset: Some("node.acacia".to_string()),
                type_name: "Node".to_string(),
                output_path: output_path.to_string_lossy().to_string(),
                output_hash: acacia_asset::hash_file(output_path).unwrap(),
                dependencies: Vec::new(),
            }],
        })
        .unwrap();
    let manifest_path = acacia_asset::target_import_manifest_path(cache_dir, &target);
    std::fs::create_dir_all(manifest_path.parent().unwrap()).unwrap();
    std::fs::write(manifest_path, manifest.to_toml().unwrap()).unwrap();
}

#[test]
fn default_state_is_empty_and_honest() {
    let snapshot = EditorState::default().snapshot();

    assert_eq!(snapshot.project_name, "No Project");
    assert!(snapshot.project_path.is_empty());
    assert!(snapshot.nodes.is_empty());
    assert!(snapshot.assets.is_empty());
    assert!(snapshot.console_entries.is_empty());
    assert_eq!(snapshot.viewport_status, "No world loaded.");
    assert!(!snapshot.is_world_dirty);
    assert!(!snapshot.is_asset_registry_dirty);
    assert!(!snapshot.is_project_settings_dirty);
    assert!(!snapshot.are_scripts_dirty);
    assert!(!snapshot.is_project_dirty);
    assert_eq!(snapshot.dirty_state, EditorDirtyState::default());
    assert!(!snapshot.can_undo);
    assert!(!snapshot.can_redo);
}

#[test]
fn world_create_rename_delete_and_undo_round_trip() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);

    state.create_node();
    state.rename_selected_node("Player").unwrap();
    let created_snapshot = state.snapshot();

    assert_eq!(created_snapshot.nodes.len(), 1);
    assert_eq!(created_snapshot.selected_node_name, "Player");
    assert!(created_snapshot.can_save_world);
    assert!(created_snapshot.is_world_dirty);

    state.delete_selected_node();
    assert_eq!(state.snapshot().nodes.len(), 1);

    state.create_node();
    state.delete_selected_node();
    assert_eq!(state.snapshot().nodes.len(), 1);

    state.undo();
    assert_eq!(state.snapshot().nodes.len(), 2);

    state.undo();
    assert_eq!(state.snapshot().selected_node_name, "Player");
}

#[test]
fn world_dirty_state_tracks_save_and_undo_to_saved_nodes() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(root_id.clone(), "Root")]);

    assert!(!state.snapshot().is_world_dirty);

    state.select_node(&root_id);
    state.rename_selected_node("Player").unwrap();
    assert!(state.snapshot().is_world_dirty);

    state.mark_world_saved();
    assert!(!state.snapshot().is_world_dirty);

    state.rename_selected_node("Camera").unwrap();
    assert!(state.snapshot().is_world_dirty);

    state.undo();
    assert!(!state.snapshot().is_world_dirty);
}

#[test]
fn dirty_state_tracks_assets_settings_and_scripts_independently() {
    let mut state = EditorState::default();
    state.set_assets(vec![AssetEntry::new(
        "asset-1",
        "main.acacia",
        "Node",
        "assets/worlds/main.acacia",
    )]);

    assert!(!state.snapshot().is_project_dirty);

    state.set_assets_dirty(vec![AssetEntry::new(
        "asset-2",
        "player.cs",
        "Script",
        "assets/scripts/player.cs",
    )]);
    let snapshot = state.snapshot();
    assert!(snapshot.is_asset_registry_dirty);
    assert!(snapshot.is_project_dirty);
    assert_eq!(
        snapshot.dirty_state,
        EditorDirtyState {
            world: false,
            asset_registry: true,
            project_settings: false,
            scripts: false,
        }
    );

    state.mark_assets_saved();
    state.mark_project_settings_dirty();
    state.mark_scripts_dirty();
    let snapshot = state.snapshot();
    assert!(!snapshot.is_asset_registry_dirty);
    assert!(snapshot.is_project_settings_dirty);
    assert!(snapshot.are_scripts_dirty);
    assert!(snapshot.is_project_dirty);

    state.mark_project_settings_saved();
    state.mark_scripts_saved();
    assert!(!state.snapshot().is_project_dirty);
}

#[test]
fn asset_registry_replacements_are_undoable() {
    let mut state = EditorState::default();
    state.set_assets(vec![AssetEntry::new(
        "asset-1",
        "main.acacia",
        "Node",
        "assets/worlds/main.acacia",
    )]);
    state.select_asset("asset-1");

    state.replace_assets_undoable(
        "Import asset",
        vec![AssetEntry::new(
            "asset-2",
            "player.node_asset",
            "NodeAsset",
            "assets/player.node_asset",
        )],
    );
    let imported = state.snapshot();
    assert!(imported.is_asset_registry_dirty);
    assert!(imported.can_undo);
    assert_eq!(imported.undo_label, "Import asset");
    assert_eq!(imported.assets[0].id, "asset-2");
    assert!(imported.selected_asset_id.is_empty());

    state.undo();
    let restored = state.snapshot();
    assert!(!restored.is_asset_registry_dirty);
    assert_eq!(restored.assets[0].id, "asset-1");
    assert_eq!(restored.selected_asset_id, "asset-1");

    state.redo();
    let redone = state.snapshot();
    assert!(redone.is_asset_registry_dirty);
    assert_eq!(redone.assets[0].id, "asset-2");
    assert!(redone.selected_asset_id.is_empty());
}

#[test]
fn set_assets_clears_undo_history_for_manual_import() {
    // A manual, user-invoked import replaces the asset list via `set_assets`,
    // which clears the undo history — today's accepted behavior.
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(root_id.clone(), "Root")]);
    state.set_assets(vec![AssetEntry::new(
        "asset-1",
        "hero.fbx",
        "Model",
        "assets/hero.fbx",
    )]);

    // Build a non-empty undo history with a node edit.
    state.select_node(&root_id);
    state.rename_selected_node("Player").unwrap();
    assert!(state.snapshot().can_undo, "node edit should be undoable");

    state.set_assets(vec![
        AssetEntry::new("asset-1", "hero.fbx", "Model", "assets/hero.fbx"),
        AssetEntry::new("asset-2", "prop.fbx", "Model", "assets/prop.fbx"),
    ]);

    let snapshot = state.snapshot();
    assert!(!snapshot.can_undo, "manual import must clear undo history");
    assert!(!snapshot.can_redo);
    assert_eq!(snapshot.assets.len(), 2, "asset list is refreshed");
    assert_eq!(snapshot.assets[1].id, "asset-2");
}

#[test]
fn set_assets_preserving_history_keeps_undo_history_for_background_import() {
    // The background auto-import path refreshes the asset list without clearing
    // the undo history: a file reimported in the background must not nuke the
    // user's in-progress edits.
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(root_id.clone(), "Root")]);
    state.set_assets(vec![AssetEntry::new(
        "asset-1",
        "hero.fbx",
        "Model",
        "assets/hero.fbx",
    )]);

    // Build a non-empty undo history with a node edit.
    state.select_node(&root_id);
    state.rename_selected_node("Player").unwrap();
    assert!(state.snapshot().can_undo, "node edit should be undoable");

    state.set_assets_preserving_history(vec![
        AssetEntry::new("asset-1", "hero.fbx", "Model", "assets/hero.fbx")
            .with_import_fingerprint("reimported"),
        AssetEntry::new("asset-2", "prop.fbx", "Model", "assets/prop.fbx"),
    ]);

    let snapshot = state.snapshot();
    assert!(
        snapshot.can_undo,
        "background import must preserve undo history"
    );
    assert_eq!(snapshot.assets.len(), 2, "asset list is refreshed");
    assert_eq!(snapshot.assets[0].import_fingerprint, "reimported");

    // The preserved node edit still undoes correctly, independent of the
    // reimported asset list (a World command restores nodes only).
    state.undo();
    let undone = state.snapshot();
    assert_eq!(
        undone.nodes[0].name, "Root",
        "node edit undoes after a background reimport"
    );
    assert_eq!(
        undone.assets.len(),
        2,
        "undoing a node edit leaves the reimported asset list intact"
    );
}

#[test]
fn set_assets_preserving_history_rebuilds_instances_from_reimported_fragments() {
    let project = tempfile::tempdir().unwrap();
    let fragment_id = acacia_core::AssetId::new();
    let fragment_path = "assets/hero.glb#node.acacia";
    let cache_dir = acacia_asset::project_import_cache_dir(project.path());
    let cache_path = acacia_asset::target_cache_path(
        &cache_dir,
        &acacia_asset::ImportTarget::default(),
        fragment_id,
    );
    std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
    std::fs::write(
        &cache_path,
        acacia_node::binary::write_binary(&typed_node_asset_file(10.0)).unwrap(),
    )
    .unwrap();
    write_fragment_manifest(&cache_dir, fragment_id, &cache_path);

    let mut state = EditorState::default();
    state.set_project("Project", project.path().to_string_lossy(), "Ready");
    state.set_component_manifest(typed_component_manifest());
    state.set_assets(vec![AssetEntry::new(
        fragment_id.to_string(),
        "hero",
        "Node",
        fragment_path,
    )
    .with_import_fingerprint("first")]);
    attach_world_document(&mut state);
    let instance_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![instance_node(&instance_id, fragment_path, None)]);
    state.select_node(&instance_id);
    state.rename_selected_node("Renamed Instance").unwrap();
    assert!(state.snapshot().can_undo);

    let gain = |state: &EditorState| {
        state
            .expanded_nodes()
            .iter()
            .find(|node| node.id == instance_id)
            .unwrap()
            .components["TypedSample"]
            .as_table()
            .unwrap()["gain"]
            .as_float()
            .unwrap()
    };
    assert_eq!(gain(&state), 10.0);
    assert!(state.node_asset_sources.contains_key(fragment_path));

    std::fs::write(
        &cache_path,
        acacia_node::binary::write_binary(&typed_node_asset_file(20.0)).unwrap(),
    )
    .unwrap();
    write_fragment_manifest(&cache_dir, fragment_id, &cache_path);
    state.set_assets_preserving_history(vec![AssetEntry::new(
        fragment_id.to_string(),
        "hero",
        "Node",
        fragment_path,
    )
    .with_import_fingerprint("second")]);

    assert_eq!(gain(&state), 20.0);
    assert!(
        state.snapshot().can_undo,
        "rebuilding the expanded instance must preserve authored undo history"
    );
}
