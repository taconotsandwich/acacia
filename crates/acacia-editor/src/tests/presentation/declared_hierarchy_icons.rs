use crate::presentation::hierarchy::world_hierarchy_rows;
use crate::state::{EditorState, Node, NodeDimension, ScriptBehaviorEntry, ScriptDimension};
use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
    DescriptorKey, EditorIcons,
};

fn descriptor(name: &str, icon: &str) -> ComponentDescriptor {
    ComponentDescriptor::new(
        DescriptorKey::new(format!("game.{name}")).unwrap(),
        name,
        ComponentDimension::Any,
    )
    .with_authoring(
        "Same display name",
        ComponentCategory::Core,
        ComponentClassification::authoring(),
    )
    .with_icon(icon)
}

fn value() -> acacia_binary::Value {
    acacia_binary::Value::Table(acacia_binary::Table::new())
}

#[test]
fn hierarchy_uses_visible_descriptors_in_declaration_order() {
    let mut node = Node::new_with_dimension("node", "Node", NodeDimension::General);
    for name in ["Alpha", "Zed", "Hidden", "Runtime"] {
        node.components.insert(name.into(), value());
    }
    let mut state = EditorState::default();
    state.set_nodes(vec![node]);
    let mut snapshot = state.snapshot();
    let mut hidden = descriptor("Hidden", EditorIcons::PHOTO);
    hidden.classification.hidden = true;
    let mut runtime = descriptor("Runtime", EditorIcons::CUBE);
    runtime.classification = ComponentClassification::runtime_only();
    snapshot.component_descriptors = vec![
        hidden,
        runtime,
        descriptor("Zed", EditorIcons::SUN),
        descriptor("Alpha", EditorIcons::CAMERA),
    ];
    for filter in ["", "Node"] {
        snapshot.presentation.hierarchy.filter = filter.into();
        assert_eq!(
            world_hierarchy_rows(&snapshot)[0].icon_token,
            EditorIcons::SUN
        );
    }
    snapshot.component_descriptors.swap(2, 3);
    assert_eq!(
        world_hierarchy_rows(&snapshot)[0].icon_token,
        EditorIcons::CAMERA
    );
    let mut live = snapshot.nodes[0].clone();
    live.components.remove("Alpha");
    snapshot.play_nodes = Some(vec![live].into());
    assert_eq!(
        world_hierarchy_rows(&snapshot)[0].icon_token,
        EditorIcons::SUN
    );
}

#[test]
fn hierarchy_carries_script_icon_choices_and_defaults() {
    let mut node = Node::new_with_dimension("node", "Node", NodeDimension::General);
    node.scripts.insert("Game.Manager".into(), value());
    let mut state = EditorState::default();
    state.set_nodes(vec![node]);
    let mut snapshot = state.snapshot();
    let mut script =
        ScriptBehaviorEntry::managed("Game.Manager", "Manager", 1, 0, ScriptDimension::General)
            .unwrap();
    script.descriptor.icon = Some("assets/icons/manager.png".into());
    snapshot.script_behaviors = vec![script];
    assert_eq!(
        world_hierarchy_rows(&snapshot)[0].icon_token,
        "assets/icons/manager.png"
    );
    snapshot.script_behaviors[0].descriptor.icon = Some(EditorIcons::SCRIPT.into());
    assert_eq!(
        world_hierarchy_rows(&snapshot)[0].icon_token,
        EditorIcons::SCRIPT
    );
    snapshot.script_behaviors[0]
        .descriptor
        .classification
        .hidden = true;
    assert_eq!(
        world_hierarchy_rows(&snapshot)[0].icon_token,
        EditorIcons::DOCUMENT
    );
}

#[test]
fn hierarchy_without_authoring_components_uses_the_node_kind() {
    for (dimension, expected) in [
        (NodeDimension::General, EditorIcons::DOCUMENT),
        (NodeDimension::D2, EditorIcons::SQUARES_2X2),
        (NodeDimension::D3, EditorIcons::CUBE),
    ] {
        let mut node = Node::new_with_dimension("node", "Node", dimension);
        node.components.insert("Camera3D".into(), value());
        let mut state = EditorState::default();
        state.set_nodes(vec![node]);
        assert_eq!(
            world_hierarchy_rows(&state.snapshot())[0].icon_token,
            expected
        );
    }
}
