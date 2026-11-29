use super::*;
use crate::managed_editor::NodeCreationDeclaration;

#[test]
fn declaration_creation_validates_dimension_and_preserves_undo() {
    crate::initialize_editor_registry();
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    let mut declarations = ManagedEditorDeclarations::default();
    assert!(!create_node_from_declaration(&mut session, &declarations, "test").is_success());
    let before = session.snapshot().nodes;
    declarations.node_creations.push(NodeCreationDeclaration {
        id: "test".into(),
        menu_path: "Create/Test".into(),
        display_name: "Test".into(),
        dimension: "invalid".into(),
        components: Vec::new(),
        icon_id: String::new(),
        order: 0,
        placement: String::new(),
        command_id: None,
    });
    assert!(!create_node_from_declaration(&mut session, &declarations, "test").is_success());
    assert_eq!(session.snapshot().nodes, before);
    declarations.node_creations[0].dimension = "general".into();
    let result = create_node_from_declaration(&mut session, &declarations, "test");
    assert!(result.is_success(), "{result:?}");
    let snapshot = session.snapshot();
    let node = snapshot
        .nodes
        .iter()
        .find(|node| node.id == snapshot.selected_node_id)
        .unwrap();
    assert_eq!(node.dimension, NodeDimension::General);
    assert_eq!(node.name, "Test");
    session.undo();
    assert_eq!(session.snapshot().nodes, before);
}
