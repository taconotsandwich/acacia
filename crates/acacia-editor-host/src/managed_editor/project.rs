use std::path::Path;

use super::{
    DeclarationProducer, ManagedEditorDeclarations, ManagedEditorLoadError, RustDeclarationProducer,
};

pub fn load_builtin_editor_declarations(
) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
    #[cfg(all(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-ui"
    ))]
    return super::bootstrap::coreclr_builtin_declarations();
    #[cfg(not(all(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-ui"
    )))]
    Ok(ManagedEditorDeclarations::default())
}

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

pub fn load_project_editor_declarations(
    project_root: &Path,
    extra_plugin_assembly: Option<&Path>,
) -> Result<ManagedEditorDeclarations, super::ManagedEditorLoadError> {
    let assembly = match extra_plugin_assembly {
        Some(path) => Some(path.to_path_buf()),
        None => acacia_editor::project::built_script_assembly(project_root)
            .map_err(|error| super::ManagedEditorLoadError::Project(error.to_string()))?,
    };
    #[cfg(all(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-ui"
    ))]
    let managed = Some(super::default_declaration_producer());
    #[cfg(not(all(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-ui"
    )))]
    let managed = None;
    super::load_project_startup_declarations(project_root, managed, assembly.as_deref())
}

/// Load everything before replacing the active declarations and registrations.
pub fn reload_project_editor_declarations(
    session: &mut acacia_editor::session::EditorSession,
    current: &mut ManagedEditorDeclarations,
    script_assembly_path: Option<&Path>,
) -> Result<acacia_api_manifest::DescriptorManifest, ManagedEditorLoadError> {
    let manifest = match session.component_manifest().cloned() {
        Some(manifest) => manifest,
        None => acacia_editor_manifest::build_builtin_manifest()
            .map_err(|error| ManagedEditorLoadError::Project(error.to_string()))?,
    };
    let declarations =
        load_project_editor_declarations(Path::new(session.project_path()), script_assembly_path)?;
    apply_startup_inspector_editors(session, &declarations);
    *current = declarations;
    Ok(manifest)
}
