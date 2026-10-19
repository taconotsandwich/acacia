use std::path::Path;

use super::{
    DeclarationProducer, ExtensionProvider, LoadedEditorDeclarations, ManagedEditorDeclarations,
    ManagedEditorLoadError, RustDeclarationProducer,
};

pub fn load_builtin_editor_declarations() -> Result<LoadedEditorDeclarations, ManagedEditorLoadError>
{
    #[cfg(all(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-ui"
    ))]
    return super::bootstrap::coreclr_builtin_declarations().map(|document| {
        LoadedEditorDeclarations::from_provider(document, ExtensionProvider::CoreClr)
    });
    #[cfg(not(all(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-ui"
    )))]
    Ok(LoadedEditorDeclarations::default())
}

/// Load one complete startup set. Rust artifacts are validated before asking
/// the managed host to reload, and callers install the result only on success.
pub fn load_project_startup_declarations(
    project_root: &Path,
    managed: Option<&dyn DeclarationProducer>,
    extra_plugin_assembly: Option<&Path>,
) -> Result<LoadedEditorDeclarations, ManagedEditorLoadError> {
    let rust = match RustDeclarationProducer::for_project(project_root)? {
        Some(producer) => producer.startup_declarations(None, &|_| Ok(()))?,
        None => ManagedEditorDeclarations::default(),
    };
    let mut declarations = match managed {
        Some(producer) => LoadedEditorDeclarations::from_provider(
            producer.startup_declarations(extra_plugin_assembly, &|candidate| {
                let mut composed = candidate.clone();
                composed.append(rust.clone(), "managed editor", "Rust editor")?;
                Ok(())
            })?,
            ExtensionProvider::CoreClr,
        ),
        None => LoadedEditorDeclarations::default(),
    };
    declarations.append(
        LoadedEditorDeclarations::from_provider(rust, ExtensionProvider::Rust),
        "managed editor",
        "Rust editor",
    )?;
    Ok(declarations)
}

/// Install only the session-facing declaration registrations. The shell owns
/// the full document and projects its menus and windows from that same value.
/// Only managed component editors get hooks; a Rust editor is metadata until
/// Rust editor code runs in the editor.
pub fn apply_startup_component_editors(
    session: &mut acacia_editor::session::EditorSession,
    loaded: &LoadedEditorDeclarations,
) -> acacia_editor::session::EditorCommandResult {
    let component_types: Vec<String> = loaded
        .invocations
        .managed_component_editors()
        .map(str::to_owned)
        .collect();
    let hooks: Option<Box<dyn acacia_editor::session::ComponentEditorHooks + Send>> =
        (!component_types.is_empty()).then(|| Box::new(super::ManagedComponentEditors) as _);
    session.replace_component_editors(component_types, hooks)
}

pub fn load_project_editor_declarations(
    project_root: &Path,
    extra_plugin_assembly: Option<&Path>,
) -> Result<LoadedEditorDeclarations, super::ManagedEditorLoadError> {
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
