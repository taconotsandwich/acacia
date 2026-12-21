use super::ManagedEditorDeclarations;
use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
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
    let Some(dimension) = acacia_node::engine::node_dimension_from_serialized_key(&declaration.dimension) else {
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
#[path = "../tests/managed_editor/node_creation/mod.rs"]
mod tests;
