use super::*;

#[test]
fn duplicate_long_name_stays_loader_valid() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    let long_name = "a".repeat(MAX_NODE_NAME_LEN);
    state.set_nodes(vec![Node::new(root_id.clone(), long_name)]);

    state.select_node(&root_id);
    state.duplicate_selected_node();
    let snapshot = state.snapshot();
    let duplicate = snapshot
        .nodes
        .iter()
        .find(|node| node.id == snapshot.selected_node_id)
        .unwrap();

    assert!(duplicate.name.len() <= MAX_NODE_NAME_LEN);
    assert!(validate_node_name(&duplicate.id, &duplicate.name).is_ok());
}

#[test]
fn delete_only_root_is_blocked() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(root_id.clone(), "Root")]);

    state.select_node(&root_id);
    state.delete_selected_node();
    let snapshot = state.snapshot();

    assert_eq!(snapshot.nodes.len(), 1);
    assert_eq!(snapshot.nodes[0].id, root_id);
    assert!(
        snapshot
            .console_entries
            .iter()
            .any(|entry| entry.message == "Root node cannot be deleted.")
    );
}

#[test]
fn to_node_file_allows_multiple_world_roots() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_nodes(vec![
        Node::new(Uuid::new_v4().to_string(), "Root"),
        Node::new(Uuid::new_v4().to_string(), "Second Root"),
    ]);

    let result = state.to_node_file();

    assert_eq!(result.unwrap().nodes.len(), 2);
}

#[test]
fn to_node_file_rejects_loader_invalid_node_name() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_nodes(vec![Node::new(Uuid::new_v4().to_string(), "bad/name")]);

    let result = state.to_node_file();

    assert!(matches!(
        result,
        Err(EditorStateError::InvalidNodeName { .. })
    ));
}

#[test]
fn to_node_file_rejects_nonfinite_transform() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_nodes(vec![
        Node::new(Uuid::new_v4().to_string(), "Root").with_transform(
            [f32::NAN, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
        ),
    ]);

    let result = state.to_node_file();

    assert!(matches!(
        result,
        Err(EditorStateError::InvalidTransform { .. })
    ));
}

#[test]
fn to_node_file_rejects_zero_rotation() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_nodes(vec![
        Node::new(Uuid::new_v4().to_string(), "Root").with_transform(
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
        ),
    ]);

    let result = state.to_node_file();

    assert!(matches!(
        result,
        Err(EditorStateError::InvalidTransform { .. })
    ));
}

#[test]
fn to_node_file_accepts_loader_valid_small_rotation() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_nodes(vec![
        Node::new(Uuid::new_v4().to_string(), "Root").with_transform(
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0001],
            [1.0, 1.0, 1.0],
        ),
    ]);

    let result = state.to_node_file();

    assert!(result.is_ok());
}

#[test]
fn rename_allows_empty_loader_valid_name() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(root_id.clone(), "Root")]);
    state.select_node(&root_id);

    let result = state.rename_selected_node("");
    let snapshot = state.snapshot();

    assert!(result.is_ok());
    assert_eq!(snapshot.selected_node_name, "");
    assert!(state.to_node_file().is_ok());
}

#[test]
fn to_node_file_preserves_node_fields() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4();
    state.set_nodes(vec![
        Node::new(node_id.to_string(), "Player").with_transform(
            [1.0, 2.0, 3.0],
            [0.0, 0.0, 0.0, 1.0],
            [2.0, 2.0, 2.0],
        ),
    ]);

    let node_file = state.to_node_file().unwrap();

    assert_eq!(node_file.nodes[0].id, node_id);
    assert_eq!(node_file.nodes[0].name, "Player".into());
    let transform_3d = node_file.nodes[0].transform_3d.as_ref().unwrap();
    assert_eq!(transform_3d.position, [1.0, 2.0, 3.0]);
    assert_eq!(transform_3d.scale, [2.0, 2.0, 2.0]);
}

#[test]
fn editor_world_round_trip_preserves_serialized_reference_tables() {
    let node_id = Uuid::new_v4();
    let mut refs = SerializedReferenceTable::new();
    refs.insert(
        1,
        SerializedReferenceEntry::new(
            0xa100,
            vec![0; 8],
            std::collections::BTreeMap::from([("Label".to_string(), b"kept".to_vec())]),
        )
        .unwrap(),
    )
    .unwrap();

    let mut state = EditorState::default();
    state
        .load_world_document(
            "Assets/Worlds/references.acacia",
            NodeFile {
                header: NodeHeader {
                    id: Uuid::new_v4(),
                    name: "References".to_string(),
                    format_version: NODE_FILE_FORMAT,
                    settings: NodeSettings::default(),
                },
                nodes: vec![NodeData {
                    id: node_id,
                    name: "Root".into(),
                    order: 0,
                    parent: None,
                    dimension: Some("general".into()),
                    transform_3d: None,
                    transform_2d: None,
                    components: acacia_binary::Table::new(),
                    scripts: acacia_binary::Table::new(),
                    refs: refs.clone(),
                    instance: None,
                    overrides: None,
                }],
            },
        )
        .unwrap();

    state.select_node(&node_id.to_string());
    state.rename_selected_node("Edited Root").unwrap();
    let saved = state.to_node_file().unwrap();

    assert_eq!(saved.nodes[0].name, "Edited Root".into());
    assert_eq!(saved.nodes[0].refs, refs);
}

/// A node file of another version is refused with an error, not a panic, and
/// the open world stays as it was.
#[test]
fn load_world_document_refuses_an_unsupported_node_file_version() {
    let mut state = EditorState::default();
    state.new_world("assets/worlds/kept.acacia");
    let kept_ids = state
        .nodes
        .iter()
        .map(|node| node.id.clone())
        .collect::<Vec<_>>();

    let error = state
        .load_world_document(
            "assets/worlds/other.acacia",
            NodeFile {
                header: NodeHeader {
                    id: Uuid::new_v4(),
                    name: "Other".to_string(),
                    format_version: u32::MAX,
                    settings: NodeSettings::default(),
                },
                nodes: Vec::new(),
            },
        )
        .unwrap_err();

    assert!(matches!(error, NodeError::UnknownFormatVersion(u32::MAX)));
    assert_eq!(
        error.to_string(),
        format!("node file: unsupported version {}; expected 1", u32::MAX)
    );
    assert_eq!(
        state.world_document_path(),
        Some("assets/worlds/kept.acacia")
    );
    assert_eq!(
        state
            .nodes
            .iter()
            .map(|node| node.id.clone())
            .collect::<Vec<_>>(),
        kept_ids
    );
}
