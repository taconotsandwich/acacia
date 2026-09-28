use super::*;
use acacia_node::{component_table_enabled, COMPONENT_METADATA_TABLE};

#[test]
fn component_section_enable_is_undoable_and_hidden_from_fields() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let id = Uuid::new_v4().to_string();
    let mut node = Node::new(&id, "Actor");
    node.components.insert(
        "Marker".into(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_nodes(vec![node]);
    state.select_node(&id);
    state
        .set_section_enabled_on_node(&id, "Marker", false)
        .unwrap();
    let snapshot = state.snapshot();
    let section = snapshot
        .inspector_sections
        .iter()
        .find(|s| s.component == "Marker")
        .unwrap();
    assert!(!section.enabled);
    assert!(section
        .fields
        .iter()
        .all(|f| f.name != COMPONENT_METADATA_TABLE));
    let saved = state.to_node_file().unwrap();
    assert!(!component_table_enabled(
        saved.nodes[0].components["Marker"].as_table().unwrap()
    ));
    state.undo();
    assert!(
        state
            .snapshot()
            .inspector_sections
            .iter()
            .find(|s| s.component == "Marker")
            .unwrap()
            .enabled
    );
    state.redo();
    assert!(
        !state
            .snapshot()
            .inspector_sections
            .iter()
            .find(|s| s.component == "Marker")
            .unwrap()
            .enabled
    );
}

#[test]
fn transform_enable_survives_edits_and_serialization_in_both_dimensions() {
    for dimension in [NodeDimension::D2, NodeDimension::D3] {
        let mut state = EditorState::default();
        attach_world_document(&mut state);
        let id = Uuid::new_v4().to_string();
        let mut node = Node::new_with_dimension(&id, "Actor", dimension);
        if dimension == NodeDimension::D2 {
            node.transform_2d = Some(TransformData2D::default());
        }
        state.set_nodes(vec![node]);
        state.select_node(&id);
        let section = transform_section_title(dimension);
        state
            .set_section_enabled_on_node(&id, section, false)
            .unwrap();
        state
            .set_selected_node_transform_field(
                "position",
                if dimension == NodeDimension::D2 {
                    "2, 3"
                } else {
                    "2, 3, 4"
                },
            )
            .unwrap();
        assert!(
            !state
                .snapshot()
                .inspector_sections
                .iter()
                .find(|s| s.fold_key == section)
                .unwrap()
                .enabled
        );
        let file = state.to_node_file().unwrap();
        let source = toml::to_string(&file).unwrap();
        let restored = acacia_node::parse_node_file(&source).unwrap();
        let node = Node::from_node_data(restored.nodes[0].clone(), NODE_FILE_FORMAT);
        assert!(!node.transform_enabled());
    }
}
