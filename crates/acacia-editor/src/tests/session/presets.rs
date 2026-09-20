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

// Like `preset_session`, but also keeps the backing `TempDir` alive for the
// caller: this composed action, unlike the bare preset paths above, writes
// the primitive-mesh asset to disk, so the project directory must still
// exist when the test runs (a bare `preset_session()` call drops its
// `TempDir` -- and deletes the directory -- the moment it returns).
#[test]
fn session_create_primitive_mesh_node_creates_asset_and_referencing_node() {
    // Finding E9's mesh-primitive track: a bare MeshFilter3D+MeshRenderer3D
    // preset would create a node whose Mesh field defaults to empty (no
    // mechanism seeds an AssetRef field from a just-created asset), so it
    // would render invisible. `create_primitive_mesh_node` composes asset
    // creation with a node that already references it.
    let (_temp, mut session, before) = preset_session_with_temp_dir();

    let (result, node_id) = session.create_primitive_mesh_node("cube", "Cube");

    assert_eq!(result.status, EditorCommandStatus::Succeeded, "{result:?}");
    let node_id = node_id.expect("composed create returns the new node id");
    assert_eq!(session.snapshot().nodes.len(), before + 1);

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
    let mesh_asset_id = filter
        .get("Mesh")
        .and_then(acacia_binary::Value::as_str)
        .expect("Mesh field must be seeded with the created asset id")
        .to_string();

    assert!(
        session
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.id == mesh_asset_id && asset.kind == "acacia.mesh.mesh"),
        "the node's Mesh field must reference an asset that actually exists"
    );
}

#[test]
fn session_create_primitive_mesh_node_fails_without_a_node_when_the_asset_write_fails() {
    let (_temp, mut session, before) = preset_session_with_temp_dir();

    // An unsupported shape fails at the asset-creation step; no node should be
    // created (the composed action is not "half done").
    let (result, node_id) = session.create_primitive_mesh_node("dodecahedron", "Weird");

    assert_eq!(result.status, EditorCommandStatus::Failed);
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
