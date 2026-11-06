use super::*;

/// Manifest mirroring the shape the preset path depends on: a `Camera3D`
/// component, plus a `MeshFilter3D` + `MeshRenderer3D` pair where the renderer
/// carries an `Enabled` bool defaulting to `true` (harvested from `default_fn`)
/// so we can assert the descriptor default flows into the preset node.
fn preset_test_manifest() -> DescriptorManifest {
    fn descriptor(key: &str, name: &str) -> ComponentDescriptor {
        acacia_api_desc::component_descriptor!(
            DescriptorKey::new(key).unwrap(),
            name,
            name,
            ComponentCategory::Custom("test".to_string()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        )
    }

    let camera = descriptor("acacia.test.Camera3D", "Camera3D");
    let camera_2d = descriptor("acacia.test.Camera2D", "Camera2D");
    let filter = descriptor("acacia.test.MeshFilter3D", "MeshFilter3D");
    let mut renderer = descriptor("acacia.test.MeshRenderer3D", "MeshRenderer3D");
    let mut enabled = acacia_api_desc::field_descriptor!("Enabled", "Enabled", FieldType::Bool);
    enabled.default_value = Some(DescriptorValue::new(true));
    renderer.fields.push(enabled);

    let mut manifest = DescriptorManifest::new();
    manifest.components.push(camera);
    manifest.components.push(camera_2d);
    manifest.components.push(filter);
    manifest.components.push(renderer);
    manifest
}

#[test]
fn create_preset_node_seeds_all_components_with_descriptor_defaults() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(preset_test_manifest());

    let node_id = state
        .create_node_with_preset(
            "Mesh",
            &["MeshFilter3D", "MeshRenderer3D"],
            NodeDimension::D3,
        )
        .unwrap();

    let node_file = state.to_node_file().unwrap();
    assert_eq!(node_file.nodes.len(), 1);
    let node = &node_file.nodes[0];
    assert_eq!(node.name, "Mesh".into());
    assert!(node.components.contains_key("MeshFilter3D"));
    let renderer = node
        .components
        .get("MeshRenderer3D")
        .and_then(acacia_binary::Value::as_table)
        .expect("renderer component table");
    // The default_fn-harvested `Enabled = true` flows into the preset node.
    assert_eq!(
        renderer.get("Enabled"),
        Some(&acacia_binary::Value::Boolean(true))
    );
    // The new node is selected, exactly like bare creation.
    assert_eq!(state.snapshot().selected_node_id, node_id);
}

#[test]
fn create_preset_node_is_a_single_undoable_command() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(preset_test_manifest());

    state
        .create_node_with_preset("Camera", &["Camera3D"], NodeDimension::D3)
        .unwrap();
    assert_eq!(state.snapshot().nodes.len(), 1);
    assert!(state.snapshot().can_undo);

    // A single undo removes the whole node (create + component attach is ONE
    // step, not two).
    state.undo();
    assert_eq!(state.snapshot().nodes.len(), 0);
}

#[test]
fn create_preset_node_uniquifies_the_base_name() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(preset_test_manifest());

    state
        .create_node_with_preset("Camera", &["Camera3D"], NodeDimension::D3)
        .unwrap();
    // Clear the selection so the second node lands as a sibling root, not a
    // child, keeping the name comparison about uniquification only.
    state.clear_selection();
    state
        .create_node_with_preset("Camera", &["Camera3D"], NodeDimension::D3)
        .unwrap();

    let names: Vec<String> = state
        .snapshot()
        .nodes
        .iter()
        .map(|node| node.name.clone())
        .collect();
    assert!(names.contains(&"Camera".to_string()));
    assert!(names.contains(&"Camera 2".to_string()));
}

#[test]
fn create_preset_node_rejects_unknown_component_without_mutating() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(preset_test_manifest());

    let result =
        state.create_node_with_preset("Broken", &["Camera3D", "NotAComponent"], NodeDimension::D3);
    assert!(matches!(
        result,
        Err(EditorStateError::UnknownComponent(name)) if name == "NotAComponent"
    ));
    // Nothing created, nothing pushed onto the undo stack.
    assert_eq!(state.snapshot().nodes.len(), 0);
    assert!(!state.snapshot().can_undo);
}

#[test]
fn create_primitive_mesh_node_seeds_the_mesh_field_and_stays_a_single_undo_step() {
    // Finding E9's mesh-primitive track: `component_default_table` always
    // defaults an AssetRef field to empty, so a bare MeshFilter3D+
    // MeshRenderer3D preset would create an invisible mesh. The field-seed
    // path must land the given asset id on the filter's `Mesh` field, while
    // still landing as ONE undoable command (create + component-attach +
    // field-seed all in the same step).
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(preset_test_manifest());

    let node_id = state
        .create_primitive_mesh_node("Cube", "asset-cube-id")
        .unwrap();

    let node_file = state.to_node_file().unwrap();
    assert_eq!(node_file.nodes.len(), 1);
    let node = &node_file.nodes[0];
    assert_eq!(node.name, "Cube".into());
    let filter = node
        .components
        .get("MeshFilter3D")
        .and_then(acacia_binary::Value::as_table)
        .expect("mesh filter component table");
    assert_eq!(
        filter.get("Mesh"),
        Some(&acacia_binary::Value::String("asset-cube-id".to_string()))
    );
    assert!(node.components.contains_key("MeshRenderer3D"));
    assert_eq!(state.snapshot().selected_node_id, node_id);

    state.undo();
    assert_eq!(state.snapshot().nodes.len(), 0);
}

#[test]
fn create_mesh_node_for_existing_asset_references_the_asset_and_is_a_single_undo_step() {
    // Drag-to-instantiate fallback (C4): a dropped mesh/model asset with no
    // `node.acacia` sibling seeds a MeshFilter3D+MeshRenderer3D node pointing at
    // the EXISTING asset id, as one undoable command. Same node shape as the
    // primitive path, but no asset is authored here (the dropped asset already
    // exists on disk; the state layer only builds the referencing node).
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(preset_test_manifest());

    let node_id = state
        .create_mesh_node_for_existing_asset(
            "Hero",
            "imported-hero-mesh",
            NewNodeParent::SelectionOrTopLevel,
        )
        .unwrap();

    let node_file = state.to_node_file().unwrap();
    assert_eq!(node_file.nodes.len(), 1);
    let node = &node_file.nodes[0];
    assert_eq!(node.name, "Hero".into());
    let filter = node
        .components
        .get("MeshFilter3D")
        .and_then(acacia_binary::Value::as_table)
        .expect("mesh filter component table");
    assert_eq!(
        filter.get("Mesh"),
        Some(&acacia_binary::Value::String(
            "imported-hero-mesh".to_string()
        ))
    );
    assert!(node.components.contains_key("MeshRenderer3D"));
    assert_eq!(state.snapshot().selected_node_id, node_id);

    state.undo();
    assert_eq!(state.snapshot().nodes.len(), 0);
}

#[test]
fn create_mesh_node_for_existing_asset_at_seeds_the_drop_position() {
    // The viewport-drop variant places the new node at the drop point, the same
    // way `instantiate_node_asset_at` positions an instanced node.
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(preset_test_manifest());

    let node_id = state
        .create_mesh_node_for_existing_asset_at("Hero", "imported-hero-mesh", [1.5, 2.5, 3.5])
        .unwrap();

    let node = state
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .expect("created mesh node");
    assert_eq!(node.position, [1.5, 2.5, 3.5]);
    let filter = node
        .components
        .get("MeshFilter3D")
        .and_then(acacia_binary::Value::as_table)
        .expect("mesh filter component table");
    assert_eq!(
        filter.get("Mesh"),
        Some(&acacia_binary::Value::String(
            "imported-hero-mesh".to_string()
        ))
    );

    state.undo();
    assert_eq!(state.snapshot().nodes.len(), 0);
}

// -- Dimension-aware node creation and reparent ------------------------
//
// The engine (`acacia_node::load`) treats `transform_2d.is_some()` as the 2D
// marker and rejects any parent/child edge whose dimensions differ
// (`MixedDimensionHierarchy`). The viewport's in-memory reload runs that
// exact check, so a world the editor produces must keep every edge
// dimensionally consistent. These tests use the engine loader itself as the
// oracle: they strip components (the bare node world has no descriptors for
// them) and load the produced hierarchy, asserting the dimension rule
// accepts the edges just as the live viewport would.

/// Prove the engine's dimensional-hierarchy rule accepts every parent/child
/// edge the editor produced. Components/scripts are stripped because the
/// bare node world registers no descriptors for them; transforms and parent
/// edges (all the dimension check reads) are preserved.
pub(super) fn assert_world_loads_into_node_world(state: &EditorState) {
    use acacia_app::App;
    use acacia_node::{NodePlugin, load_node_file_into_world_with_sources};

    let mut node_file = state.to_node_file().expect("world serializes");
    for node in &mut node_file.nodes {
        node.components = acacia_binary::Table::new();
        node.scripts = acacia_binary::Table::new();
    }

    let mut app = App::new();
    app.add_plugin(NodePlugin);
    load_node_file_into_world_with_sources(&mut app.world, &node_file).unwrap_or_else(|err| {
        panic!("engine should accept the editor world, but rejected it: {err}")
    });
}

pub(super) fn dimension_preset_state() -> EditorState {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(preset_test_manifest());
    state
}
