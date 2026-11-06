use super::*;

/// Build a single-root strict node-asset file whose root carries `dimension`. The
/// instantiate-gate tests inject this into `node_asset_sources` so the gate reads
/// the asset's root kind without disk access (the resolver checks the cache
/// first). A 2D root also carries an identity `transform_2d` so the file is
/// internally consistent, though the gate keys solely on the `dimension` key.
fn rooted_node_file(dimension: NodeDimension) -> NodeFile {
    let transform_2d = (dimension == NodeDimension::D2).then(TransformData2D::default);
    let transform_3d = (dimension == NodeDimension::D3).then(TransformData3D::default);
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "rooted".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Root".into(),
            order: 0,
            parent: None,
            dimension: Some(dimension.as_serialized_key().into()),
            transform_3d,
            transform_2d,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    }
}

/// Stage a world whose lone host node has `parent_dim`, plus a cached node
/// asset whose root is `asset_dim`, ready for an instantiate-gate assertion.
/// Returns `(state, asset_path, parent_id)`.
fn dimension_gate_state(
    asset_dim: NodeDimension,
    parent_dim: NodeDimension,
) -> (EditorState, &'static str, String) {
    let path = "node_asset://rooted";
    let mut state = EditorState::default();
    state
        .node_asset_sources
        .insert(path.to_string(), rooted_node_file(asset_dim));
    attach_world_document(&mut state);
    let parent_id = Uuid::new_v4().to_string();
    let mut host = Node::new_with_dimension(parent_id.clone(), "Host", parent_dim);
    if parent_dim == NodeDimension::D2 {
        host = host.with_transform_2d(TransformData2D::default());
    }
    state.set_nodes(vec![host]);
    (state, path, parent_id)
}

/// A 3D-rooted asset attaches under a 3D parent (same dimension) and at the
/// file root (no parent). Both are allowed; the new instance appears.
#[test]
fn instantiate_3d_rooted_under_3d_parent_and_top_level_succeeds() {
    let (mut state, path, parent_id) = dimension_gate_state(NodeDimension::D3, NodeDimension::D3);

    let under_parent = state
        .instantiate_node_asset(path, Some(parent_id.clone()))
        .expect("3D-rooted asset attaches under a 3D parent");
    assert_eq!(
        state
            .nodes
            .iter()
            .find(|node| node.id == under_parent)
            .and_then(|node| node.parent_id.as_deref()),
        Some(parent_id.as_str()),
    );

    let top_level = state
        .instantiate_node_asset(path, None)
        .expect("3D-rooted asset attaches at the file root");
    assert!(
        state
            .nodes
            .iter()
            .find(|node| node.id == top_level)
            .map(|node| node.parent_id.is_none())
            .unwrap_or(false)
    );
}

/// A 2D-rooted asset attaches under a 2D parent (same dimension).
#[test]
fn instantiate_2d_rooted_under_2d_parent_succeeds() {
    let (mut state, path, parent_id) = dimension_gate_state(NodeDimension::D2, NodeDimension::D2);

    let id = state
        .instantiate_node_asset(path, Some(parent_id.clone()))
        .expect("2D-rooted asset attaches under a 2D parent");
    assert_eq!(
        state
            .nodes
            .iter()
            .find(|node| node.id == id)
            .and_then(|node| node.parent_id.as_deref()),
        Some(parent_id.as_str()),
    );
}

/// A dimensional-rooted asset under a NON-matching dimensional parent is
/// rejected with the mixed-dimension error, a console warning, and no world
/// mutation or history entry.
#[test]
fn instantiate_3d_rooted_under_2d_parent_is_rejected_without_mutating() {
    let (mut state, path, parent_id) = dimension_gate_state(NodeDimension::D3, NodeDimension::D2);
    let before_count = state.nodes.len();
    let before_undo = state.snapshot().undo_label;
    let before_console = state.console_entries.len();

    let result = state.instantiate_node_asset(path, Some(parent_id));
    assert!(
        matches!(result, Err(EditorStateError::MixedDimensionCreate { .. })),
        "a 3D-rooted asset under a 2D parent is a mixed-dimension violation, got {result:?}"
    );
    assert_eq!(
        state.nodes.len(),
        before_count,
        "the rejected instantiate added no node"
    );
    assert_eq!(
        state.snapshot().undo_label,
        before_undo,
        "the rejected instantiate pushed no history entry"
    );
    assert!(
        state.console_entries.len() > before_console,
        "the rejection logged a console warning"
    );
}

/// A dimensional-rooted asset attaches under a GENERAL parent: a general
/// parent accepts children of any kind.
#[test]
fn instantiate_dimensional_rooted_under_general_parent_succeeds() {
    for asset_dim in [NodeDimension::D2, NodeDimension::D3] {
        let (mut state, path, parent_id) = dimension_gate_state(asset_dim, NodeDimension::General);

        let id = state
            .instantiate_node_asset(path, Some(parent_id.clone()))
            .unwrap_or_else(|err| {
                panic!("a {asset_dim:?}-rooted asset must attach under a general parent: {err}")
            });
        assert_eq!(
            state
                .nodes
                .iter()
                .find(|node| node.id == id)
                .and_then(|node| node.parent_id.as_deref()),
            Some(parent_id.as_str()),
        );
    }
}

/// A general-rooted asset attaches under ANY parent — general, 2D, or 3D — and
/// at the file root. Every placement is allowed.
#[test]
fn instantiate_general_rooted_under_any_parent_and_top_level_succeeds() {
    for parent_dim in [NodeDimension::General, NodeDimension::D2, NodeDimension::D3] {
        let (mut state, path, parent_id) = dimension_gate_state(NodeDimension::General, parent_dim);

        state
            .instantiate_node_asset(path, Some(parent_id.clone()))
            .unwrap_or_else(|err| {
                panic!("general-rooted asset must attach under a {parent_dim:?} parent: {err}")
            });
        state
            .instantiate_node_asset(path, None)
            .unwrap_or_else(|err| {
                panic!("general-rooted asset must attach at the file root: {err}")
            });
    }
}

#[test]
fn instantiate_under_a_missing_parent_errors_cleanly_without_mutating() {
    // A drop onto a node that no longer exists (e.g. it was deleted mid-drag)
    // must error without touching the world or the history.
    let path = "node_asset://typed";
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), typed_node_asset_file(100.0));
    attach_world_document(&mut state);
    state.set_nodes(vec![Node::new(Uuid::from_u128(0x1).to_string(), "Host")]);

    let before_count = state.nodes.len();
    let before_undo_label = state.snapshot().undo_label;

    let result = state.instantiate_node_asset(path, Some("does-not-exist".to_string()));
    assert!(
        matches!(result, Err(EditorStateError::MissingParent { .. })),
        "a missing parent is reported as MissingParent, got {result:?}"
    );
    assert_eq!(
        state.nodes.len(),
        before_count,
        "the failed instantiate left the world untouched"
    );
    assert_eq!(
        state.snapshot().undo_label,
        before_undo_label,
        "the failed instantiate pushed no history entry"
    );
}

#[test]
fn instantiate_without_a_world_document_errors_cleanly() {
    // With no world open there is nowhere to place the instance; the command
    // must error rather than panic or silently no-op.
    let path = "node_asset://typed";
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), typed_node_asset_file(100.0));

    let result = state.instantiate_node_asset(path, None);
    assert!(
        matches!(result, Err(EditorStateError::NoWorldDocument)),
        "no world document is reported as NoWorldDocument, got {result:?}"
    );
}
