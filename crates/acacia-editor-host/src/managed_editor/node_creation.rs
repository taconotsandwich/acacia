use super::ManagedEditorDeclarations;
use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use acacia_editor::state::ConsoleEntry;

/// Create a node from a preset `NodeCreationDeclaration`, placing 2D and 3D
/// entries that declare `transform2d` / `transform3d` placement at
/// `viewport_focus` (falling back to `[0, 0, 0]` without a view). Command-backed
/// declarations (`command_id: Some(...)`) must run through
/// `EditorServices::create_node_from_declaration`.
pub fn create_node_from_declaration(
    session: &mut EditorSession,
    declarations: &ManagedEditorDeclarations,
    key: &str,
    viewport_focus: Option<[f32; 3]>,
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
    if let Some(command_id) = declaration.command_id.as_deref() {
        return rejected(
            session,
            format!(
                "Create node failed: declaration '{}' runs command '{}' and must be invoked through EditorServices.",
                declaration.id, command_id
            ),
        );
    }
    let Some(dimension) = acacia_node::engine::node_dimension_from_serialized_key(&declaration.dimension) else {
        return rejected(
            session,
            format!(
                "Create node failed: managed declaration '{}' has unsupported dimension '{}'.",
                declaration.id, declaration.dimension
            ),
        );
    };
    if let Some(reason) =
        acacia_script_manifest::editor::node_creation_placement_error(&declaration.dimension, &declaration.placement)
    {
        return rejected(
            session,
            format!(
                "Create node failed: managed declaration '{}' has unsupported placement '{}': {reason}.",
                declaration.id, declaration.placement
            ),
        );
    }
    let components = declaration.component_names();
    match declaration.placement.as_str() {
        "transform2d" | "transform3d" => {
            session
                .create_node_with_preset_at(
                    &declaration.display_name,
                    &components,
                    dimension,
                    viewport_focus.unwrap_or([0.0, 0.0, 0.0]),
                )
                .0
        }
        _ => {
            session
                .create_node_with_preset(&declaration.display_name, &components, dimension)
                .0
        }
    }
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
