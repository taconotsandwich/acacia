use acacia_editor::state::{EditorState, Node, NodeDimension, SectionKind};
use acacia_node::{NodeHeader, NodeSettings};
use uuid::Uuid;

/// A component without editor-visible fields is a section of its own with no
/// rows: the Y Sort marker and an unknown component stored as an empty table
/// each show a header and nothing under it. Y Sort comes with the 2D rendering
/// package.
#[test]
fn a_fieldless_component_is_a_section_without_rows() {
    let mut state = EditorState::default();
    let header = NodeHeader {
        id: Uuid::new_v4(),
        name: "main".to_string(),
        format_version: 1,
        settings: NodeSettings::default(),
    };
    state.set_world_document("assets/worlds/main.acacia", &header);
    state.set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
    let node_id = Uuid::new_v4().to_string();
    let mut node = Node::new_with_dimension(&node_id, "Sorted", NodeDimension::D2)
        .with_transform_2d(Default::default());
    for component in ["YSort", "Unknown"] {
        node.components.insert(
            component.to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
    }
    state.set_nodes(vec![node]);
    state.select_node(&node_id);

    let snapshot = state.snapshot();
    for (component, title) in [("YSort", "Y Sort"), ("Unknown", "Unknown")] {
        let section = snapshot
            .inspector_sections
            .iter()
            .find(|section| section.component == component)
            .unwrap_or_else(|| panic!("missing {component} section"));
        assert_eq!(
            (section.title.as_str(), section.kind, section.is_removable),
            (title, SectionKind::Component, true)
        );
        assert!(
            section.fields.is_empty(),
            "{component}: {:?}",
            section.fields
        );
        assert!(
            !snapshot
                .inspector_fields
                .iter()
                .any(|field| field.component == component)
        );
    }
}
