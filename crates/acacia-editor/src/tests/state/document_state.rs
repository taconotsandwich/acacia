use super::*;

use crate::state::test_project_import::publish_node_artifact;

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
        "acacia.node.nodeasset",
        "assets/worlds/main.acacia",
    )]);

    assert!(!state.snapshot().is_project_dirty);

    state.set_assets_dirty(vec![AssetEntry::new(
        "asset-2",
        "player.cs",
        "acacia.asset.script",
        "assets/scripts/csharp/player.cs",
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
        "acacia.node.nodeasset",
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
        "acacia.asset.model",
        "assets/hero.fbx",
    )]);

    // Build a non-empty undo history with a node edit.
    state.select_node(&root_id);
    state.rename_selected_node("Player").unwrap();
    assert!(state.snapshot().can_undo, "node edit should be undoable");

    state.set_assets(vec![
        AssetEntry::new("asset-1", "hero.fbx", "acacia.asset.model", "assets/hero.fbx"),
        AssetEntry::new("asset-2", "prop.fbx", "acacia.asset.model", "assets/prop.fbx"),
    ]);

    let snapshot = state.snapshot();
    assert!(!snapshot.can_undo, "manual import must clear undo history");
    assert!(!snapshot.can_redo);
    assert_eq!(snapshot.assets.len(), 2, "asset list is refreshed");
    assert_eq!(snapshot.assets[1].id, "asset-2");
}

#[test]
fn set_refreshed_assets_keeps_world_steps_for_background_import() {
    // The background auto-import path refreshes the asset list without clearing
    // the undo history: a file reimported in the background must not nuke the
    // user's in-progress world edits.
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(root_id.clone(), "Root")]);
    state.set_assets(vec![AssetEntry::new(
        "asset-1",
        "hero.fbx",
        "acacia.asset.model",
        "assets/hero.fbx",
    )]);

    // Build a non-empty undo history with a node edit.
    state.select_node(&root_id);
    state.rename_selected_node("Player").unwrap();
    assert!(state.snapshot().can_undo, "node edit should be undoable");

    state.set_refreshed_assets(
        vec![
            AssetEntry::new("asset-1", "hero.fbx", "acacia.asset.model", "assets/hero.fbx")
                .with_import_action_sha256("reimported"),
            AssetEntry::new("asset-2", "prop.fbx", "acacia.asset.model", "assets/prop.fbx"),
        ],
        true,
    );

    let snapshot = state.snapshot();
    assert!(snapshot.can_undo, "background import must preserve undo history");
    assert_eq!(snapshot.assets.len(), 2, "asset list is refreshed");
    assert_eq!(snapshot.assets[0].import_action_sha256, "reimported");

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
fn set_refreshed_assets_rebuilds_instances_from_reimported_fragments() {
    let project = tempfile::tempdir().unwrap();
    let fragment_path = "assets/hero.glb#node.acacia";
    let fragment_bytes = acacia_node::binary::write::write_binary(&typed_node_asset_file(10.0)).unwrap();
    let (fragment_id, _) =
        publish_node_artifact(project.path(), "assets/hero.glb", Some("node.acacia"), &fragment_bytes);

    let mut state = EditorState::default();
    state.set_project("Project", project.path().to_string_lossy(), "Ready");
    state.set_component_manifest(typed_component_manifest());
    state.set_assets(vec![
        AssetEntry::new(fragment_id.to_string(), "hero", "acacia.node.nodeasset", fragment_path)
            .with_import_action_sha256("first"),
    ]);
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

    let updated_fragment = acacia_node::binary::write::write_binary(&typed_node_asset_file(20.0)).unwrap();
    assert_eq!(
        publish_node_artifact(
            project.path(),
            "assets/hero.glb",
            Some("node.acacia"),
            &updated_fragment,
        )
        .0,
        fragment_id
    );
    state.set_refreshed_assets(
        vec![
            AssetEntry::new(fragment_id.to_string(), "hero", "acacia.node.nodeasset", fragment_path)
                .with_import_action_sha256("second"),
        ],
        true,
    );

    assert_eq!(gain(&state), 20.0);
    assert!(
        state.snapshot().can_undo,
        "rebuilding the expanded instance must preserve authored undo history"
    );
}

#[test]
fn world_document_generation_tracks_replacements_and_ignores_save_as() {
    let mut state = EditorState::default();
    let initial = state.world_document_generation();

    state.new_world("assets/worlds/main.acacia");
    let created = state.world_document_generation();
    assert_ne!(
        created, initial,
        "creating a world must advance world_document_generation"
    );

    let saved_file = state.to_node_file().expect("valid world file");
    state
        .load_world_document("assets/worlds/main.acacia", saved_file.clone())
        .expect("reload same world file");
    let reloaded = state.world_document_generation();
    assert_ne!(
        reloaded, created,
        "reloading or reverting the same world path and header id must advance generation"
    );

    state
        .set_world_document_path("assets/worlds/renamed.acacia")
        .expect("save as path update");
    assert_eq!(
        state.world_document_generation(),
        reloaded,
        "Save As path change must not advance world_document_generation"
    );

    state.close_world_document();
    let closed = state.world_document_generation();
    assert_ne!(closed, reloaded, "closing an open world must advance generation");

    state.close_world_document();
    assert_eq!(
        state.world_document_generation(),
        closed,
        "closing when no world is open must not advance generation"
    );

    state.new_world("assets/worlds/main.acacia");
    let reopened = state.world_document_generation();
    state.set_project("Other", "/tmp/other", "Ready");
    let after_project = state.world_document_generation();
    assert_ne!(
        after_project, reopened,
        "switching project while a world is open must advance generation"
    );

    let mut replacement = EditorState::default();
    replacement
        .load_world_document("assets/worlds/main.acacia", saved_file)
        .expect("open in replacement state");
    assert_ne!(
        replacement.world_document_generation(),
        reopened,
        "a fresh state opening a world must receive a distinct generation"
    );
}

#[test]
fn session_undo_state_accessors_match_snapshot_and_scopes() {
    let mut session = crate::session::EditorSession::new();
    session.new_world(Some("assets/worlds/main.acacia".to_string()));
    assert!(!session.can_undo());
    assert!(!session.can_redo());
    assert_eq!(session.next_undo_label(), None);
    assert_eq!(session.next_redo_label(), None);

    let gen_before = session.world_document_generation();
    assert!(session.create_node().is_success());
    assert_eq!(session.world_document_generation(), gen_before);
    assert!(session.can_undo());
    assert!(!session.can_redo());
    assert_eq!(session.next_undo_label(), Some("Create node Node"));
    assert_eq!(session.next_undo_label(), Some(session.snapshot().undo_label.as_str()));
    assert_eq!(session.next_redo_label(), None);

    let scope = session.begin_operation_scope("Batch");
    assert!(
        !session.can_undo(),
        "can_undo must be false while an operation scope is open"
    );
    assert!(
        !session.can_redo(),
        "can_redo must be false while an operation scope is open"
    );
    assert!(session.end_operation_scope(scope).is_success());
    assert!(session.can_undo());

    assert!(session.undo().is_success());
    assert!(!session.can_undo());
    assert!(session.can_redo());
    assert_eq!(session.next_undo_label(), None);
    assert_eq!(session.next_redo_label(), Some("Create node Node"));

    assert!(session.redo().is_success());
    assert!(session.can_undo());
    assert!(!session.can_redo());
    assert_eq!(session.next_undo_label(), Some("Create node Node"));
    assert_eq!(session.next_redo_label(), None);
}
