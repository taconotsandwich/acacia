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
fn transforms_reject_enablement_and_still_round_trip_edits() {
    for dimension in [NodeDimension::D2, NodeDimension::D3] {
        let mut state = EditorState::default();
        attach_world_document(&mut state);
        let id = Uuid::new_v4().to_string();
        let node = Node::new_with_dimension(&id, "Actor", dimension);
        state.set_nodes(vec![node]);
        state.select_node(&id);
        let before = state.nodes.clone();
        for enabled in [false, true] {
            assert!(state
                .set_section_enabled_on_node(&id, transform_section_title(dimension), enabled)
                .is_err());
            assert_eq!(state.nodes, before);
        }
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
        let file = state.to_node_file().unwrap();
        let source = toml::to_string(&file).unwrap();
        assert!(!source.contains(COMPONENT_METADATA_TABLE));
        let restored = acacia_node::parse_node_file(&source).unwrap();
        assert_eq!(restored.nodes[0].transform_2d, file.nodes[0].transform_2d);
        assert_eq!(restored.nodes[0].transform_3d, file.nodes[0].transform_3d);
    }
}
