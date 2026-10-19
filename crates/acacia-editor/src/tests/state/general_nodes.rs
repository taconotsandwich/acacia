use super::*;
use acacia_api_desc::{ComponentCategory, ComponentClassification, DescriptorKey};
use uuid::Uuid;

fn attach_world_document(state: &mut EditorState) {
    let header = NodeHeader {
        id: Uuid::new_v4(),
        name: "main".to_string(),
        format_version: 1,
        settings: NodeSettings::default(),
    };
    state.set_world_document("assets/worlds/main.acacia", &header);
}

fn script_behavior(full_name: &str) -> ScriptBehaviorEntry {
    ScriptBehaviorEntry::managed(
        full_name.to_string(),
        full_name
            .rsplit('.')
            .next()
            .unwrap_or(full_name)
            .to_string(),
        1,
        0,
        ScriptDimension::General,
    )
    .unwrap()
}

// --- General-node editor behavior ---

/// Build a manifest carrying one component of each dimension requirement, so
/// the dimension filter/enforcement can be exercised end to end.
fn dimensional_component_manifest() -> DescriptorManifest {
    let mk = |key: &str, name: &str, dim: ComponentDimension| {
        acacia_api_desc::component_descriptor!(
            DescriptorKey::new(key).unwrap(),
            name,
            name,
            ComponentCategory::Custom("test".to_string()),
            ComponentClassification::authoring(),
            dim,
        )
    };
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(mk(
        "acacia.test.AnyThing",
        "AnyThing",
        ComponentDimension::Any,
    ));
    manifest.components.push(mk(
        "acacia.test.TwoDThing",
        "TwoDThing",
        ComponentDimension::Requires2D,
    ));
    manifest.components.push(mk(
        "acacia.test.ThreeDThing",
        "ThreeDThing",
        ComponentDimension::Requires3D,
    ));
    manifest
}

fn general_world(node_id: &str) -> EditorState {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(dimensional_component_manifest());
    state.set_nodes(vec![Node::new_with_dimension(
        node_id,
        "Logic",
        NodeDimension::General,
    )]);
    state
}

#[test]
fn general_node_inspector_emits_no_transform_section() {
    let node_id = Uuid::new_v4().to_string();
    let mut state = general_world(&node_id);
    state.select_node(&node_id);

    let sections = state.snapshot().inspector_sections;
    assert!(
        sections.iter().any(|s| s.kind == SectionKind::Intrinsic),
        "a general node still shows its Node section"
    );
    assert!(
        !sections.iter().any(|s| s.kind == SectionKind::Transform),
        "a general node must have no Transform section: {sections:?}"
    );
}

#[test]
fn dimensional_node_inspector_keeps_its_transform_section() {
    // Sanity: the general-node suppression must not strip the Transform
    // section off a 3D node.
    let node_id = Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_nodes(vec![Node::new(&node_id, "Cube")]);
    state.select_node(&node_id);

    assert!(
        state
            .snapshot()
            .inspector_sections
            .iter()
            .any(|s| s.kind == SectionKind::Transform),
        "a 3D node keeps its Transform section"
    );
}

#[test]
fn dimensional_transform_section_titles_use_concrete_type_names() {
    for (dimension, expected_title) in [
        (NodeDimension::D2, "Transform2D"),
        (NodeDimension::D3, "Transform3D"),
    ] {
        let node_id = Uuid::new_v4().to_string();
        let mut state = EditorState::default();
        attach_world_document(&mut state);
        state.set_nodes(vec![Node::new_with_dimension(
            &node_id,
            expected_title,
            dimension,
        )]);
        state.select_node(&node_id);

        let transform_section = state
            .snapshot()
            .inspector_sections
            .into_iter()
            .find(|section| section.kind == SectionKind::Transform)
            .unwrap_or_else(|| panic!("{dimension:?} node should expose a Transform section"));
        assert_eq!(transform_section.title, expected_title);
        assert_eq!(transform_section.fold_key, expected_title);
    }
}

#[test]
fn component_attaches_to_enforces_general_accepts_only_any() {
    use NodeDimension::{General, D2, D3};
    assert!(component_attaches_to(ComponentDimension::Any, General));
    assert!(component_attaches_to(ComponentDimension::Any, D2));
    assert!(component_attaches_to(ComponentDimension::Any, D3));
    assert!(!component_attaches_to(
        ComponentDimension::Requires2D,
        General
    ));
    assert!(!component_attaches_to(
        ComponentDimension::Requires3D,
        General
    ));
    assert!(component_attaches_to(ComponentDimension::Requires2D, D2));
    assert!(!component_attaches_to(ComponentDimension::Requires2D, D3));
    assert!(component_attaches_to(ComponentDimension::Requires3D, D3));
    assert!(!component_attaches_to(ComponentDimension::Requires3D, D2));
}

#[test]
fn script_attaches_to_covers_every_rule_direction() {
    use NodeDimension::{General, D2, D3};
    // general script: anywhere.
    assert!(script_attaches_to(ScriptAttachRule::Anywhere, General));
    assert!(script_attaches_to(ScriptAttachRule::Anywhere, D2));
    assert!(script_attaches_to(ScriptAttachRule::Anywhere, D3));
    // dimensional scripts: matching node only, never general.
    assert!(script_attaches_to(ScriptAttachRule::Requires2D, D2));
    assert!(!script_attaches_to(ScriptAttachRule::Requires2D, D3));
    assert!(!script_attaches_to(ScriptAttachRule::Requires2D, General));
    assert!(script_attaches_to(ScriptAttachRule::Requires3D, D3));
    assert!(!script_attaches_to(ScriptAttachRule::Requires3D, General));
}

#[test]
fn attach_requires3d_component_to_general_node_is_rejected_with_status() {
    let node_id = Uuid::new_v4().to_string();
    let mut state = general_world(&node_id);

    let result = state.attach_component_to_node(&node_id, "ThreeDThing");
    assert!(
        matches!(
            result,
            Err(EditorStateError::ComponentDimensionMismatch { ref component, node_dim, .. })
                if component == "ThreeDThing" && node_dim == "General"
        ),
        "a Requires3D component on a general node is rejected: {result:?}"
    );
    // Nothing was attached and a console warning was pushed.
    assert!(
        !state.nodes[0].components.contains_key("ThreeDThing"),
        "the rejected attach mutated nothing"
    );
    assert!(
        state
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("ThreeDThing")),
        "the rejected attach reported a status"
    );
}

#[test]
fn attach_any_component_to_general_node_succeeds() {
    let node_id = Uuid::new_v4().to_string();
    let mut state = general_world(&node_id);

    state
        .attach_component_to_node(&node_id, "AnyThing")
        .expect("an Any component attaches to a general node");
    assert!(state.nodes[0].components.contains_key("AnyThing"));
}

#[test]
fn attach_dimensional_script_to_general_node_is_rejected_with_status() {
    let node_id = Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_nodes(vec![Node::new_with_dimension(
        &node_id,
        "Logic",
        NodeDimension::General,
    )]);
    let mut behavior = script_behavior("Game.Mover3D");
    behavior.descriptor.dimension = ScriptDimension::D3.component_dimension();
    state.set_script_behavior_manifest(vec![behavior], None);

    let result = state.attach_script_to_node(&node_id, "Game.Mover3D");
    assert!(
        matches!(
            result,
            Err(EditorStateError::ScriptDimensionMismatch { ref script, node_dim, .. })
                if script == "Game.Mover3D" && node_dim == "General"
        ),
        "an AcaciaScript3D on a general node is rejected: {result:?}"
    );
    assert!(
        state.nodes[0].scripts.is_empty(),
        "the rejected script attach mutated nothing"
    );
}

#[test]
fn attach_general_script_to_general_node_succeeds() {
    let node_id = Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_nodes(vec![Node::new_with_dimension(
        &node_id,
        "Logic",
        NodeDimension::General,
    )]);
    let mut behavior = script_behavior("Game.Manager");
    behavior.descriptor.dimension = ScriptDimension::General.component_dimension();
    state.set_script_behavior_manifest(vec![behavior], None);

    state
        .attach_script_to_node(&node_id, "Game.Manager")
        .expect("a general script attaches to a general node");
    assert!(state.nodes[0].scripts.contains_key("Game.Manager"));
}

#[test]
fn frameable_node_id_returns_self_for_dimensional_node() {
    let node_id = Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_nodes(vec![Node::new(&node_id, "Cube")]);

    assert_eq!(state.frameable_node_id(&node_id), Some(node_id));
}

#[test]
fn frameable_node_id_walks_up_to_nearest_dimensional_ancestor() {
    // Cube (3D) -> Logic (general) -> Inner (general). Frame-selecting Inner
    // falls back to Cube, the nearest dimensional ancestor.
    let cube = Uuid::new_v4().to_string();
    let logic = Uuid::new_v4().to_string();
    let inner = Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_nodes(vec![
        Node::new(&cube, "Cube"),
        Node::new_with_dimension(&logic, "Logic", NodeDimension::General)
            .with_parent_id(Some(cube.clone())),
        Node::new_with_dimension(&inner, "Inner", NodeDimension::General)
            .with_parent_id(Some(logic.clone())),
    ]);

    assert_eq!(state.frameable_node_id(&inner), Some(cube));
}

#[test]
fn frameable_node_id_is_none_for_general_rooted_logic_file() {
    // A general-rooted file of pure logic has no dimensional node to fall back
    // to, so frame-selected no-ops (the viewport reports a status).
    let root = Uuid::new_v4().to_string();
    let child = Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_nodes(vec![
        Node::new_with_dimension(&root, "Root", NodeDimension::General),
        Node::new_with_dimension(&child, "Child", NodeDimension::General)
            .with_parent_id(Some(root.clone())),
    ]);

    assert_eq!(state.frameable_node_id(&child), None);
    assert_eq!(state.frameable_node_id("does-not-exist"), None);
}
