use acacia_editor::{
    host::EditorHost,
    project::open_project_into_state_with_progress,
    session::EditorSession,
    settings_fields::SettingsCategory,
    state::{ConsoleEntry, EditorState},
};
use acacia_editor_manifest::{
    NativeRefreshError, NativeScriptManifestRefresh, ProjectComponentManifestError, build_builtin_manifest,
    build_project_component_manifest,
};
use acacia_editor_protocol::startup::StartupProgress;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum ProjectOpenError {
    #[error("could not open editor project at {}: {source}", path.display())]
    OpenProject {
        path: PathBuf,
        #[source]
        source: Box<acacia_editor::project::EditorProjectError>,
    },

    #[error(transparent)]
    ProjectManifest(#[from] ProjectComponentManifestError),

    #[error(transparent)]
    BuiltinManifest(#[from] acacia_node::NodeError),
}

/// Build the in-process editor host from the startup project. The built-in
/// component manifest is injected after construction so the inspector renders
/// typed component rows, and it is re-applied by the host across project
/// open/create. Opening is read-only display; the world is never saved.
pub fn open_project(project_root: &Path) -> Result<(EditorHost, EditorSession), ProjectOpenError> {
    open_project_with_progress(project_root, &|_| {})
}

/// [`open_project`], reporting the steps of an editor start to `progress` as
/// it reaches them.
pub fn open_project_with_progress(
    project_root: &Path,
    progress: StartupProgress<'_>,
) -> Result<(EditorHost, EditorSession), ProjectOpenError> {
    #[cfg(test)]
    crate::initialize_editor_registry();
    // A project's Rust scripts reach the inspector through the native behaviour
    // manifest, so rewrite it before the open reads it - from the script
    // manifests the project's plugins published when the project was last built.
    // Nothing of the project is compiled or loaded here; the documents are read,
    // the plugins are not. A plugin that has published none yet simply keeps the
    // manifest it already had.
    let refresh = acacia_editor_manifest::refresh_native_script_manifest(project_root);
    let mut state = EditorState::default();
    let (_info, import_service) = open_project_into_state_with_progress(&mut state, project_root, None, progress)
        .map_err(|source| ProjectOpenError::OpenProject {
            path: project_root.to_path_buf(),
            source: Box::new(source),
        })?;
    let mut session =
        EditorSession::from_project(state, import_service).with_settings_categories(project_settings_categories());
    report_native_script_refresh(&mut session, refresh);
    session.set_component_manifest_resolver(|path| build_project_component_manifest(path).map_err(Into::into));
    session.set_component_manifest(build_project_component_manifest(project_root)?);
    Ok((EditorHost::new(), session))
}

/// Console the outcome of the pre-open manifest refresh. Only a hard failure is a
/// warning: a project with no plugins, or with plugins nobody has built yet, is a
/// normal state the play flow already prompts about.
fn report_native_script_refresh(
    session: &mut EditorSession,
    refresh: Result<NativeScriptManifestRefresh, NativeRefreshError>,
) {
    match refresh {
        Ok(NativeScriptManifestRefresh::NoPlugins)
        | Ok(NativeScriptManifestRefresh::NoScripts)
        | Ok(NativeScriptManifestRefresh::Written { .. }) => {}
        Ok(NativeScriptManifestRefresh::NotBuilt { plugin }) => {
            session.push_console_entry(ConsoleEntry::info(
                format!(
                    "Rust plugin '{plugin}' has published no script manifest; its scripts \
                     stay out of the attach list until the project is built."
                ),
                "scripting",
            ));
        }
        Err(error) => {
            session.push_console_entry(ConsoleEntry::warn(
                format!("Rust script manifest refresh failed: {error}"),
                "scripting",
            ));
        }
    }
}

/// Create a configured session for recovering from a project that could not open.
pub fn empty_editor() -> Result<(EditorHost, EditorSession), ProjectOpenError> {
    #[cfg(test)]
    crate::initialize_editor_registry();
    let mut session = EditorSession::new().with_settings_categories(project_settings_categories());
    session.set_component_manifest_resolver(|path| build_project_component_manifest(path).map_err(Into::into));
    session.set_component_manifest(build_builtin_manifest()?);
    Ok((EditorHost::new(), session))
}

pub fn project_settings_categories() -> Vec<SettingsCategory> {
    acacia_editor_manifest::project_settings_metadata()
        .into_iter()
        .map(|metadata| SettingsCategory {
            scope: metadata.scope,
            key: metadata.key.into(),
            label: metadata.label.into(),
            schema: metadata.schema,
            defaults: metadata.defaults,
            type_name: metadata.type_name.map(str::to_owned),
        })
        .chain(std::iter::once(acacia_editor::editor_preferences::settings_category()))
        .collect()
}

#[cfg(test)]
#[path = "tests/project_init/mod.rs"]
mod tests;
