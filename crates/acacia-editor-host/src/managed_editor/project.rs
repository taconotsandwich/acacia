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
    retire_rust: &dyn Fn() -> Result<(), ManagedEditorLoadError>,
) -> Result<LoadedEditorDeclarations, ManagedEditorLoadError> {
    let mut rust = match RustDeclarationProducer::for_project(project_root)? {
        Some(producer) => producer.startup_declarations(None, &|_| Ok(()))?,
        None => ManagedEditorDeclarations::default(),
    };
    let rust_image = acacia_project::native_plugins::editor_image::EditorImage::load(project_root)
        .map_err(ManagedEditorLoadError::Project)?;
    if let Some(image) = &rust_image {
        let editor = RustDeclarationProducer::new(image.declarations.clone())
            .startup_declarations(None, &|_| Ok(()))?;
        // SAFETY: The separate editor builder publishes this image and its
        // generated C ABI. Validate its document before retiring old code.
        let executable = unsafe { acacia_editor_rs::LoadedEditorImage::load(&image.library) }
            .map_err(ManagedEditorLoadError::Project)?;
        let actual = executable
            .call("declarations", serde_json::Value::Null, None)
            .map_err(ManagedEditorLoadError::Project)?;
        let actual: ManagedEditorDeclarations = serde_json::from_value(actual)
            .map_err(|error| ManagedEditorLoadError::Project(error.to_string()))?;
        if actual != editor {
            return Err(ManagedEditorLoadError::Project(
                "The Rust editor image does not match its declaration artifact".into(),
            ));
        }
        rust.append(editor, "Rust game metadata", "Rust editor code")?;
    }
    let retired = std::cell::Cell::new(false);
    let mut declarations = match managed {
        Some(producer) => LoadedEditorDeclarations::from_provider(
            producer.startup_declarations(extra_plugin_assembly, &|candidate| {
                let mut composed = candidate.clone();
                composed.append(rust.clone(), "managed editor", "Rust editor")?;
                if !retired.replace(true) {
                    retire_rust()?;
                }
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
    declarations.rust_image = rust_image;
    if !retired.replace(true) {
        retire_rust()?;
    }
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

/// List the declared settings pages in the session's settings target. The
/// shared validator has already limited each scope to `project` or `user`.
pub fn apply_startup_settings_pages(
    session: &mut acacia_editor::session::EditorSession,
    declarations: &ManagedEditorDeclarations,
) {
    session.set_settings_pages(
        declarations
            .settings_pages
            .iter()
            .map(|page| acacia_editor::settings_fields::SettingsPage {
                path: page.path.clone(),
                scope: if page.scope == "user" {
                    acacia_app::SettingsScope::User
                } else {
                    acacia_app::SettingsScope::Project
                },
                keywords: page.keywords.clone(),
            })
            .collect(),
    );
}

/// Install the tools the declarations name into the session's tool set.
pub fn apply_declared_tools(
    session: &mut acacia_editor::session::EditorSession,
    declarations: &ManagedEditorDeclarations,
) {
    session.replace_declared_tools(
        declarations
            .tools
            .iter()
            .map(|tool| {
                acacia_editor::state::ToolEntry::declared(
                    tool.id.clone(),
                    tool.display_name.clone(),
                    tool.icon.clone(),
                    tool.order,
                )
                .with_component_target(tool.component_target.clone())
                .with_dimensions(tool.dimensions.clone())
            })
            .collect(),
    );
}

pub fn load_project_editor_declarations(
    project_root: &Path,
    extra_plugin_assembly: Option<&Path>,
    retire_rust: &dyn Fn() -> Result<(), ManagedEditorLoadError>,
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
    super::load_project_startup_declarations(
        project_root,
        managed,
        assembly.as_deref(),
        retire_rust,
    )
}
