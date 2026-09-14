use super::ManagedEditorDeclarations;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession,
};
use acacia_editor::state::{ConsoleEntry, NodeDimension};

pub fn create_node_from_declaration(
    session: &mut EditorSession,
    declarations: &ManagedEditorDeclarations,
    key: &str,
) -> EditorCommandResult {
    let Some(declaration) = declarations
        .node_creations
        .iter()
        .find(|declaration| declaration.id == key)
    else {
        return rejected(
            session,
            format!("Create node failed: managed declaration '{key}' is not loaded."),
        );
    };
    let Some(dimension) = NodeDimension::from_serialized_key(&declaration.dimension) else {
        return rejected(
            session,
            format!(
                "Create node failed: managed declaration '{}' has unsupported dimension '{}'.",
                declaration.id, declaration.dimension
            ),
        );
    };
    let components = declaration.component_names();
    session
        .create_node_with_preset(&declaration.display_name, &components, dimension)
        .0
}

fn rejected(session: &mut EditorSession, message: String) -> EditorCommandResult {
    session.push_console_entry(ConsoleEntry::error(&message, "world nodes"));
    EditorCommandResult::failed(
        message,
        "world nodes",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Console],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::managed_editor::NodeCreationDeclaration;

    #[test]
    fn declaration_creation_validates_dimension_and_preserves_undo() {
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
}
