use std::{collections::BTreeSet, path::Path};

use super::{
    DeclarationProducer, ExtensionProvider, LoadedEditorDeclarations, ManagedEditorDeclarations,
    ManagedEditorLoadError, RustEditor,
};

/// The linked package editor plugins an extension load runs, and what they
/// declare.
#[derive(Clone, Debug, Default)]
pub struct LinkedDeclarations {
    pub plugins: BTreeSet<String>,
    pub document: ManagedEditorDeclarations,
}

impl LinkedDeclarations {
    /// What the chosen `plugins` of the linked `editors` declare.
    pub fn of(
        editors: &dyn acacia_editor_rs::LinkedEditors,
        plugins: BTreeSet<String>,
    ) -> Result<Self, ManagedEditorLoadError> {
        if plugins.is_empty() {
            return Ok(Self::default());
        }
        let document = editors.declarations(&plugins)?;
        let document =
            serde_json::from_value(document).map_err(|error| ManagedEditorLoadError::Project(error.to_string()))?;
        Ok(Self { plugins, document })
    }
}

/// The built-in managed declarations and those of the `linked` package
/// editor plugins.
pub fn load_builtin_editor_declarations(
    linked: &LinkedDeclarations,
) -> Result<LoadedEditorDeclarations, ManagedEditorLoadError> {
    let mut declarations = LoadedEditorDeclarations::from_provider(
        super::bootstrap::coreclr_builtin_declarations()?,
        ExtensionProvider::CoreClr,
    );

    declarations.append(linked_editor_declarations(linked), "managed editor", "package editors")?;
    Ok(declarations)
}

/// The declarations of the chosen linked package editor plugins, which run
/// in the editor's own process.
fn linked_editor_declarations(linked: &LinkedDeclarations) -> LoadedEditorDeclarations {
    if linked.plugins.is_empty() {
        return LoadedEditorDeclarations::default();
    }
    let mut declarations = LoadedEditorDeclarations::from_provider(linked.document.clone(), ExtensionProvider::Linked);
    declarations.linked_plugins = linked.plugins.clone();
    declarations
}

/// Lifecycle hooks run while loading or reloading project declarations.
pub struct ReloadHooks<'a> {
    /// Runs after candidate validation succeeds and before the previous managed session stops.
    pub before_stop: &'a dyn Fn(),
    /// Runs once the previous managed session has stopped, to retire linked package editors.
    pub retire_rust: &'a dyn Fn() -> Result<(), ManagedEditorLoadError>,
    /// Runs once between stopping old code and starting new code, returning the reloaded native plugins.
    pub replace_native_plugins: &'a dyn Fn() -> super::producer::NativeLibraries,
}

/// Load one complete startup set: the managed declarations and those of the
/// `linked` package editor plugins. Callers install the result only on
/// success; `hooks` sequences teardown and plugin replacement around the swap.
pub fn load_project_startup_declarations(
    project_root: &Path,
    managed: Option<&dyn DeclarationProducer>,
    extra_plugin_assembly: Option<&Path>,
    user_paths: Option<&acacia_paths::AcaciaPaths>,
    linked: &LinkedDeclarations,
    hooks: ReloadHooks<'_>,
) -> Result<LoadedEditorDeclarations, ManagedEditorLoadError> {
    let linked = linked_editor_declarations(linked);
    let mut window_state = user_paths
        .map(|paths| super::EditorWindowStateLocation::for_project(paths, project_root))
        .transpose()?;
    let saved_state = window_state.as_mut().map(|location| {
        let state = super::read_rust_window_state(location, ExtensionProvider::Linked.state_name());
        location.ignore_saved_state = state.is_err();
        state
    });
    let retired = std::cell::Cell::new(false);
    let replaced = std::cell::Cell::new(false);
    let retire_and_replace = || -> Result<super::producer::NativeLibraries, ManagedEditorLoadError> {
        if !retired.replace(true) {
            (hooks.retire_rust)()?;
        }
        if replaced.replace(true) {
            Ok(Default::default())
        } else {
            Ok((hooks.replace_native_plugins)())
        }
    };
    let mut declarations = match managed {
        Some(producer) => LoadedEditorDeclarations::from_provider(
            producer.reload_declarations(
                extra_plugin_assembly,
                window_state.as_ref(),
                &crate::project_packages::enabled_packages_for_project(project_root)
                    .map_err(|error| ManagedEditorLoadError::Project(error.to_string()))?,
                &|candidate| {
                    let mut composed = candidate.clone();
                    composed.append(linked.document.clone(), "managed editor", "package editors")?;
                    Ok(())
                },
                hooks.before_stop,
                &retire_and_replace,
            )?,
            ExtensionProvider::CoreClr,
        ),
        None => LoadedEditorDeclarations::default(),
    };
    declarations.append(linked, "managed editor", "package editors")?;
    declarations.window_state = saved_state;
    if !retired.get() {
        (hooks.before_stop)();
    }
    retire_and_replace()?;
    Ok(declarations)
}

/// Install only the session-facing declaration registrations. The shell owns
/// the full document and projects its menus and windows from that same value.
/// Executable providers install their component hooks and field drawers.
/// A declaration whose Rust code is not executable keeps the default rows.
pub fn apply_startup_component_editors(
    session: &mut acacia_editor::session::EditorSession,
    loaded: &LoadedEditorDeclarations,
    rust: &[RustEditor],
) -> acacia_editor::session::EditorCommandResult {
    let executable: Vec<_> = rust.iter().map(RustEditor::provider).collect();
    let multi_edit_drawers: BTreeSet<&str> = loaded
        .document
        .field_drawers
        .iter()
        .filter(|drawer| drawer.supports_multi_edit)
        .map(|drawer| drawer.attribute.as_str())
        .collect();
    session.replace_field_drawers(
        loaded
            .invocations
            .field_drawers(&executable)
            .map(|attribute| (attribute.to_owned(), multi_edit_drawers.contains(attribute))),
    );
    let multi_edit_editors: BTreeSet<&str> = loaded
        .document
        .component_editors
        .iter()
        .filter(|editor| editor.supports_multi_edit)
        .map(|editor| editor.component_type.as_str())
        .collect();
    let component_types: Vec<(String, bool)> = loaded
        .invocations
        .component_editors(&executable)
        .map(|component_type| (component_type.to_owned(), multi_edit_editors.contains(component_type)))
        .collect();
    let hooks = super::component_editor_hooks::hooks(&loaded.invocations, rust);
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

/// Install the tools the declarations name into the session's tool set. An
/// icon that `embedded` finds in the editor itself shows from there.
pub fn apply_declared_tools(
    session: &mut acacia_editor::session::EditorSession,
    declarations: &ManagedEditorDeclarations,
    embedded: &dyn Fn(&str) -> Option<&'static [u8]>,
) {
    session.replace_declared_tools(
        declarations
            .tools
            .iter()
            .map(|tool| {
                let mut entry = acacia_editor::state::ToolEntry::declared(
                    tool.id.clone(),
                    tool.display_name.clone(),
                    tool.icon.clone(),
                    tool.order,
                )
                .with_component_target(tool.component_target.clone())
                .with_dimensions(tool.dimensions.clone());
                if let Some(bytes) = embedded(&tool.icon) {
                    entry.icon = acacia_editor::state::ToolIcon::Embedded {
                        path: tool.icon.clone(),
                        bytes,
                    };
                }
                entry
            })
            .collect(),
    );
}

pub fn load_project_editor_declarations(
    project_root: &Path,
    extra_plugin_assembly: Option<&Path>,
    user_paths: Option<&acacia_paths::AcaciaPaths>,
    linked: &LinkedDeclarations,
    hooks: ReloadHooks<'_>,
) -> Result<LoadedEditorDeclarations, super::ManagedEditorLoadError> {
    let assembly = match extra_plugin_assembly {
        Some(path) => Some(path.to_path_buf()),
        None => acacia_editor::project::built_script_assembly(project_root)
            .map_err(|error| super::ManagedEditorLoadError::Project(error.to_string()))?,
    };
    let managed = Some(super::default_declaration_producer());

    super::load_project_startup_declarations(project_root, managed, assembly.as_deref(), user_paths, linked, hooks)
}
