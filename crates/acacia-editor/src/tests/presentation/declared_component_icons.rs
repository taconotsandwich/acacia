use crate::state::{EditorState, Node, NodeDimension, SectionKind};
use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
    DescriptorKey, EditorIcons,
};

#[test]
fn inspector_preserves_declared_editor_icons_without_project_files() {
    let mut node = Node::new("node", "Node");
    node.components.insert(
        "Health".into(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let mut state = EditorState::default();
    state.set_nodes(vec![node]);
    state.select_node("node");
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components.push(
        ComponentDescriptor::new(
            DescriptorKey::new("game.Other").unwrap(),
            "Other",
            ComponentDimension::Any,
        )
        .with_authoring(
            "Health",
            ComponentCategory::Core,
            ComponentClassification::authoring(),
        )
        .with_icon(EditorIcons::SUN),
    );
    manifest.components.push(
        ComponentDescriptor::new(
            DescriptorKey::new("game.Health").unwrap(),
            "Health",
            ComponentDimension::Any,
        )
        .with_authoring(
            "An unrelated title",
            ComponentCategory::Core,
            ComponentClassification::authoring(),
        )
        .with_icon(EditorIcons::CAMERA),
    );
    state.set_component_manifest(manifest);
    let snapshot = state.snapshot();
    assert_eq!(
        snapshot.component_descriptors[1].icon.as_deref(),
        Some(EditorIcons::CAMERA)
    );
    let health = snapshot
        .inspector_sections
        .iter()
        .find(|section| section.component == "Health")
        .unwrap();
    assert_eq!(health.icon.as_deref(), Some(EditorIcons::CAMERA));
    assert!(
        snapshot
            .console_entries
            .iter()
            .all(|entry| !entry.message.contains("icon"))
    );
}

#[test]
fn transform_sections_carry_their_registered_descriptor_icon() {
    for (dimension, name, icon) in [
        (NodeDimension::D2, "LocalTransform2D", EditorIcons::SUN),
        (NodeDimension::D3, "LocalTransform3D", EditorIcons::CAMERA),
    ] {
        let mut state = EditorState::default();
        let mut node = Node::new_with_dimension("node", "Node", dimension);
        if dimension == NodeDimension::D2 {
            node = node.with_transform_2d(Default::default());
        }
        state.set_nodes(vec![node]);
        state.select_node("node");
        let mut manifest = acacia_api_manifest::DescriptorManifest::new();
        manifest.components.push(
            ComponentDescriptor::new(
                acacia_node::default_descriptor_key_for_component(name),
                name,
                ComponentDimension::Any,
            )
            .with_authoring(
                "A label",
                ComponentCategory::Core,
                ComponentClassification::hidden_serializable(),
            )
            .with_icon(icon),
        );
        state.set_component_manifest(manifest);
        let snapshot = state.snapshot();
        let transform = snapshot
            .inspector_sections
            .iter()
            .find(|section| section.kind == SectionKind::Transform)
            .unwrap();
        assert_eq!(transform.icon.as_deref(), Some(icon));
    }
}
