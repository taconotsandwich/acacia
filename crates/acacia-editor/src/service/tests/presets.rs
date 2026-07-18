use super::*;

#[test]
fn service_creates_typed_preset_node_with_create_hints() {
    let (mut service, before) = preset_service();

    let (result, node_id) = service.create_node_with_preset(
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
    assert_eq!(service.snapshot().nodes.len(), before + 1);
    assert_eq!(service.snapshot().selected_node_id, node_id);
    let node = service
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .unwrap();
    assert!(node.components.contains_key("MeshFilter3D"));
    assert!(node.components.contains_key("MeshRenderer3D"));
}

#[test]
fn service_typed_preset_with_unknown_component_fails_without_mutating() {
    let (mut service, before) = preset_service();

    let (result, node_id) =
        service.create_node_with_preset("Broken", &["NotAComponent"], NodeDimension::D3);

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::State));
    assert!(node_id.is_none());
    assert_eq!(service.snapshot().nodes.len(), before);
}

// Like `preset_service`, but also keeps the backing `TempDir` alive for the
// caller: this composed action, unlike the bare preset paths above, writes
// the primitive-mesh asset to disk, so the project directory must still
// exist when the test runs (a bare `preset_service()` call drops its
// `TempDir` -- and deletes the directory -- the moment it returns).
#[test]
fn service_create_primitive_mesh_node_creates_asset_and_referencing_node() {
    // Finding E9's mesh-primitive track: a bare MeshFilter3D+MeshRenderer3D
    // preset would create a node whose Mesh field defaults to empty (no
    // mechanism seeds an AssetRef field from a just-created asset), so it
    // would render invisible. `create_primitive_mesh_node` composes asset
    // creation with a node that already references it.
    let (_temp, mut service, before) = preset_service_with_temp_dir();

    let (result, node_id) = service.create_primitive_mesh_node("cube", "Cube");

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let node_id = node_id.expect("composed create returns the new node id");
    assert_eq!(service.snapshot().nodes.len(), before + 1);

    let node = service
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .unwrap();
    let filter = node
        .components
        .get("MeshFilter3D")
        .and_then(toml::Value::as_table)
        .expect("mesh filter component table");
    let mesh_asset_id = filter
        .get("Mesh")
        .and_then(toml::Value::as_str)
        .expect("Mesh field must be seeded with the created asset id")
        .to_string();

    assert!(
        service
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.id == mesh_asset_id && asset.kind == "Mesh"),
        "the node's Mesh field must reference an asset that actually exists"
    );
}

#[test]
fn service_create_primitive_mesh_node_fails_without_a_node_when_the_asset_write_fails() {
    let (_temp, mut service, before) = preset_service_with_temp_dir();

    // An unsupported shape fails at the asset-creation step; no node should be
    // created (the composed action is not "half done").
    let (result, node_id) = service.create_primitive_mesh_node("dodecahedron", "Weird");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert!(node_id.is_none());
    assert_eq!(service.snapshot().nodes.len(), before);
}

#[test]
fn service_create_mesh_node_for_existing_asset_references_the_asset_without_authoring_one() {
    // Drag-to-instantiate fallback (C4): the dropped mesh/model asset already
    // lives on disk, so the service builds ONLY the referencing node -- unlike
    // `create_primitive_mesh_node`, it must not author a new asset.
    let (_temp, mut service, before) = preset_service_with_temp_dir();
    let before_assets = service.snapshot().assets.len();

    let (result, node_id) =
        service.create_mesh_node_for_existing_asset("Hero", "already-imported-mesh");

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let node_id = node_id.expect("fallback create returns the new node id");
    assert_eq!(service.snapshot().nodes.len(), before + 1);
    // No asset was created -- the referenced id is the dropped asset's own.
    assert_eq!(service.snapshot().assets.len(), before_assets);

    let node = service
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .unwrap();
    let filter = node
        .components
        .get("MeshFilter3D")
        .and_then(toml::Value::as_table)
        .expect("mesh filter component table");
    assert_eq!(
        filter.get("Mesh").and_then(toml::Value::as_str),
        Some("already-imported-mesh"),
    );
}

#[test]
fn service_create_mesh_node_for_existing_asset_at_seeds_the_drop_position() {
    let (_temp, mut service, before) = preset_service_with_temp_dir();

    let (result, node_id) = service.create_mesh_node_for_existing_asset_at(
        "Hero",
        "already-imported-mesh",
        [4.0, 5.0, 6.0],
    );

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let node_id = node_id.expect("fallback create returns the new node id");
    assert_eq!(service.snapshot().nodes.len(), before + 1);

    let node = service
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .unwrap();
    assert_eq!(node.position, [4.0, 5.0, 6.0]);
}
