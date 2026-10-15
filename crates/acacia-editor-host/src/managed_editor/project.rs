use std::path::Path;

use super::{
    DeclarationProducer, ManagedEditorDeclarations, ManagedEditorLoadError, RustDeclarationProducer,
};

/// Load one complete startup set. Rust artifacts are validated before asking
/// the managed host to reload, and callers install the result only on success.
pub fn load_project_startup_declarations(
    project_root: &Path,
    managed: Option<&dyn DeclarationProducer>,
    extra_plugin_assembly: Option<&Path>,
) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
    let rust = match RustDeclarationProducer::for_project(project_root)? {
        Some(producer) => producer.startup_declarations(None, &|_| Ok(()))?,
        None => ManagedEditorDeclarations::default(),
    };
    let mut declarations = match managed {
        Some(producer) => producer.startup_declarations(extra_plugin_assembly, &|candidate| {
            let mut composed = candidate.clone();
            composed.append(rust.clone(), "managed editor", "Rust editor")?;
            Ok(())
        })?,
        None => ManagedEditorDeclarations::default(),
    };
    declarations.append(rust, "managed editor", "Rust editor")?;
    Ok(declarations)
}

/// Install only the session-facing declaration registrations. The shell owns
/// the full document and projects its menus and windows from that same value.
pub fn apply_startup_inspector_editors(
    session: &mut acacia_editor::session::EditorSession,
    declarations: &ManagedEditorDeclarations,
) -> acacia_editor::session::EditorCommandResult {
    session.replace_startup_inspector_editors(
        declarations
            .inspector_editors
            .iter()
            .map(|editor| acacia_editor::session::InspectorEditorDescriptor {
                id: editor.id.clone(),
                component_type: editor.component_type.stable_id.clone(),
                display_name: editor.display_name.clone(),
                priority: i64::from(editor.priority),
            })
            .collect(),
    )
}
