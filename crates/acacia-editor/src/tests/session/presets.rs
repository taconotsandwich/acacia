use super::*;
use crate::state::NewNodeParent;

#[test]
fn session_creates_typed_preset_node_with_create_hints() {
    let (mut session, before) = preset_session();

    let (result, node_id) = session.create_node_with_preset(
        "Mesh",
        &["MeshFilter3D", "MeshRenderer3D"],
        NodeDimension::D3,
    );

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    // Same hint set as bare create.
    assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::History));

    let node_id = node_id.expect("preset create returns the new node id");
    assert_eq!(session.snapshot().nodes.len(), before + 1);
    assert_eq!(session.snapshot().selected_node_id, node_id);
    let node = session
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .unwrap();
    assert!(node.components.contains_key("MeshFilter3D"));
    assert!(node.components.contains_key("MeshRenderer3D"));
}

#[test]
fn session_typed_preset_with_unknown_component_fails_without_mutating() {
    let (mut session, before) = preset_session();

    let (result, node_id) =
        session.create_node_with_preset("Broken", &["NotAComponent"], NodeDimension::D3);

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::State));
    assert!(node_id.is_none());
    assert_eq!(session.snapshot().nodes.len(), before);
}

#[test]
fn session_create_mesh_node_for_existing_asset_references_the_asset_without_authoring_one() {
    // Drag-to-instantiate fallback (C4): the dropped mesh/model asset already
    // lives on disk, so the session builds ONLY the referencing node -- unlike
    // `create_primitive_mesh_node`, it must not author a new asset.
    let (_temp, mut session, before) = preset_session_with_temp_dir();
    let before_assets = session.snapshot().assets.len();

    let (result, node_id) = session.create_mesh_node_for_existing_asset(
        "Hero",
        "already-imported-mesh",
        NewNodeParent::SelectionOrTopLevel,
    );

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let node_id = node_id.expect("fallback create returns the new node id");
    assert_eq!(session.snapshot().nodes.len(), before + 1);
    // No asset was created -- the referenced id is the dropped asset's own.
    assert_eq!(session.snapshot().assets.len(), before_assets);

    let node = session
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .unwrap();
    let filter = node
        .components
        .get("MeshFilter3D")
        .and_then(acacia_binary::Value::as_table)
        .expect("mesh filter component table");
    assert_eq!(
        filter.get("Mesh").and_then(acacia_binary::Value::as_str),
        Some("already-imported-mesh"),
    );
}

#[test]
fn session_create_mesh_node_for_existing_asset_at_seeds_the_drop_position() {
    let (_temp, mut session, before) = preset_session_with_temp_dir();

    let (result, node_id) = session.create_mesh_node_for_existing_asset_at(
        "Hero",
        "already-imported-mesh",
        [4.0, 5.0, 6.0],
    );

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let node_id = node_id.expect("fallback create returns the new node id");
    assert_eq!(session.snapshot().nodes.len(), before + 1);

    let node = session
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .unwrap();
    assert_eq!(node.position, [4.0, 5.0, 6.0]);
}

#[test]
fn viewport_asset_drop_creates_selects_and_undoes_one_positioned_node() {
    let (_temp, mut session, _) = preset_session_with_temp_dir();
    assert!(session.create_node().is_success());
    session
        .workspace
        .state
        .set_assets(vec![crate::state::AssetEntry::new(
            "mesh",
            "Hero",
            "acacia.mesh.mesh",
            "assets/hero.mesh",
        )]);
    let before = session.snapshot();
    let result = session.drop_asset_into_world(
        "mesh",
        crate::session::WorldAssetTarget::Viewport {
            position: [4.0, 5.0, 6.0],
        },
    );
    assert!(result.is_success(), "{result:?}");
    let snapshot = session.snapshot();
    let node = snapshot
        .nodes
        .iter()
        .find(|node| node.id == snapshot.selected_node_id)
        .unwrap();
    assert_eq!(node.position, [4.0, 5.0, 6.0]);
    assert!(node.parent_id.is_none());
    assert_eq!(snapshot.assets, before.assets);
    session.undo();
    assert_eq!(session.snapshot().nodes, before.nodes);
    session.redo();
    assert_eq!(session.snapshot().nodes, snapshot.nodes);
}

#[test]
fn mesh_asset_drop_uses_the_hovered_parent_and_rejects_a_missing_parent() {
    let (_temp, mut session, _) = preset_session_with_temp_dir();
    let parent = session.snapshot().nodes[0].id.clone();
    assert!(session.create_node().is_success());
    assert_ne!(session.snapshot().selected_node_id, parent);
    session
        .workspace
        .state
        .set_assets(vec![crate::state::AssetEntry::new(
            "mesh",
            "Hero",
            "acacia.mesh.mesh",
            "assets/hero.mesh",
        )]);
    let before = session.snapshot();
    let result = session.drop_asset_into_world(
        "mesh",
        crate::session::WorldAssetTarget::Hierarchy {
            parent: Some(&parent),
        },
    );
    assert!(result.is_success(), "{result:?}");
    let snapshot = session.snapshot();
    let node = snapshot
        .nodes
        .iter()
        .find(|node| node.id == snapshot.selected_node_id)
        .unwrap();
    assert_eq!(node.parent_id.as_deref(), Some(parent.as_str()));
    session.undo();
    assert_eq!(session.snapshot().nodes, before.nodes);
    assert_eq!(session.snapshot().selected_node_id, before.selected_node_id);
    let result = session.drop_asset_into_world(
        "mesh",
        crate::session::WorldAssetTarget::Hierarchy {
            parent: Some("missing"),
        },
    );
    assert!(!result.is_success());
    assert_eq!(session.snapshot().nodes, before.nodes);
    assert_eq!(session.snapshot().assets, before.assets);
}
