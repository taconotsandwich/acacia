use std::{collections::BTreeSet, path::Path};

use super::{
    DeclarationLoadRequest, DeclarationProducer, ExtensionProvider, LoadedEditorDeclarations,
    ManagedEditorDeclarations, ManagedEditorLoadError, RustEditor,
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
    load_builtin_editor_declarations_with(linked, &|| Ok(()), &|| Ok(super::NativeLibraries::new()))
}

/// [`load_builtin_editor_declarations`] with stop hooks run in
/// [`ExtensionProvider::CODE_STOP_ORDER`] around the CoreCLR session swap.
pub(crate) fn load_builtin_editor_declarations_with(
    linked: &LinkedDeclarations,
    before_stop: &dyn Fn() -> Result<(), ManagedEditorLoadError>,
    after_stop: &dyn Fn() -> Result<super::NativeLibraries, ManagedEditorLoadError>,
) -> Result<LoadedEditorDeclarations, ManagedEditorLoadError> {
    let mut declarations = LoadedEditorDeclarations::from_provider(
        super::bootstrap::coreclr_builtin_declarations_with(before_stop, after_stop)?,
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
/// Providers stop in [`ExtensionProvider::CODE_STOP_ORDER`] (`Linked`, then
/// `CoreClr`) once candidate validation passes, native plugins replace while
/// no editor code runs, and providers start in
/// [`ExtensionProvider::CODE_START_ORDER`] (`CoreClr`, then `Linked`).
pub struct ReloadHooks<'a> {
    /// Runs after candidate validation succeeds and before any provider stops.
    pub before_stop: &'a dyn Fn(),
    /// Runs during the stop phase in [`ExtensionProvider::CODE_STOP_ORDER`],
    /// before the previous managed session stops.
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
    let enabled_packages = if managed.is_some() {
        crate::project_packages::enabled_packages_for_project(project_root)
            .map_err(|error| ManagedEditorLoadError::Project(error.to_string()))?
    } else {
        Vec::new()
    };
    let window_state = user_paths
        .map(|paths| super::EditorWindowStateLocation::for_project(paths, project_root))
        .transpose()?;
    let mut window_state_warnings = Vec::new();
    let (saved_state, managed_window_state) = match window_state {
        Some(location) => {
            let state = super::read_project_window_state(&location, ExtensionProvider::Linked.state_name());
            if let Some(error) = state.envelope_error {
                window_state_warnings.push(error);
            }
            if managed.is_some() {
                window_state_warnings.extend(state.managed_warnings);
            }
            (
                Some(Ok((state.rust_windows, state.rust_warnings))),
                Some(super::ManagedWindowStateInput {
                    location,
                    saved_windows: state.managed_windows,
                }),
            )
        }
        None => (None, None),
    };
    let stopped = std::cell::Cell::new(false);
    let replaced = std::cell::Cell::new(false);
    let stop_before_coreclr = || -> Result<(), ManagedEditorLoadError> {
        if !stopped.replace(true) {
            (hooks.before_stop)();
            for provider in ExtensionProvider::CODE_STOP_ORDER {
                match provider {
                    ExtensionProvider::Linked => (hooks.retire_rust)()?,
                    ExtensionProvider::CoreClr => break,
                    ExtensionProvider::Native => {}
                }
            }
        }
        Ok(())
    };
    let replace_plugins = || -> Result<super::producer::NativeLibraries, ManagedEditorLoadError> {
        if replaced.replace(true) {
            Ok(Default::default())
        } else {
            Ok((hooks.replace_native_plugins)())
        }
    };
    let loaded_managed = match managed {
        Some(producer) => {
            let result = producer.reload_declarations(
                DeclarationLoadRequest {
                    project_root: Some(project_root),
                    extra_plugin_assembly,
                    window_state: managed_window_state.as_ref(),
                    engine_packages: &enabled_packages,
                },
                &|candidate| {
                    let mut composed = candidate.clone();
                    composed.append(linked.document.clone(), "managed editor", "package editors")?;
                    Ok(())
                },
                &stop_before_coreclr,
                &replace_plugins,
            );
            match result {
                Ok(document) => LoadedEditorDeclarations::from_provider(document, ExtensionProvider::CoreClr),
                Err(error) => {
                    for warning in window_state_warnings {
                        tracing::warn!(
                            target: "editor extensions",
                            "Acacia editor window state could not be loaded: {warning}"
                        );
                    }
                    return Err(error);
                }
            }
        }
        None => LoadedEditorDeclarations::default(),
    };
    let mut declarations = loaded_managed;
    declarations.append(linked, "managed editor", "package editors")?;
    declarations.window_state = saved_state;
    declarations.window_state_warnings = window_state_warnings;
    stop_before_coreclr()?;
    replace_plugins()?;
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
