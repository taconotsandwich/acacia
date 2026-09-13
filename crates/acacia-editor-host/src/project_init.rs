use acacia_editor::{
    host::EditorHost, session::EditorSession, settings_fields::SettingsCategory,
    state::ConsoleEntry,
};
use acacia_editor_manifest::{
    build_builtin_manifest, build_project_component_manifest, NativeScriptManifestRefresh,
};
use std::path::Path;

/// Build the in-process editor host from the startup project. The built-in
/// component manifest is injected after construction so the inspector renders
/// typed component rows, and it is re-applied by the host across project
/// open/create. Opening is read-only display; the world is never saved.
pub fn open_project(
    project_root: &Path,
) -> Result<(EditorHost, EditorSession), Box<dyn std::error::Error>> {
    // A project's Rust scripts reach the inspector through the native behaviour
    // manifest, so rewrite it before the open reads it - from the script
    // manifests the project's plugins published when the project was last built.
    // Nothing of the project is compiled or loaded here; the documents are read,
    // the plugins are not. A plugin that has published none yet simply keeps the
    // manifest it already had.
    let refresh = acacia_editor_manifest::refresh_native_script_manifest(project_root);
    let (session, _info) = EditorSession::open_project(project_root).map_err(|err| {
        std::io::Error::other(format!(
            "could not open editor project at {}: {err}",
            project_root.display()
        ))
    })?;
    let mut session = session.with_settings_categories(project_settings_categories());
    report_native_script_refresh(&mut session, refresh);
    session.set_component_manifest_resolver(build_project_component_manifest);
    session.set_component_manifest(build_project_component_manifest(project_root)?);
    Ok((EditorHost::new(), session))
}

/// Console the outcome of the pre-open manifest refresh. Only a hard failure is a
/// warning: a project with no plugins, or with plugins nobody has built yet, is a
/// normal state the play flow already prompts about.
fn report_native_script_refresh(
    session: &mut EditorSession,
    refresh: Result<NativeScriptManifestRefresh, String>,
) {
    match refresh {
        Ok(NativeScriptManifestRefresh::NoPlugins)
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
pub fn empty_editor() -> Result<(EditorHost, EditorSession), Box<dyn std::error::Error>> {
    let mut session = EditorSession::new().with_settings_categories(project_settings_categories());
    session.set_component_manifest_resolver(build_project_component_manifest);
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
            type_name: metadata.type_name.map(str::to_owned),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_session_has_authoring_metadata_without_an_open_project() {
        let (_, session) = empty_editor().unwrap();
        let snapshot = session.snapshot();
        assert!(snapshot.project_path.is_empty());
        assert!(snapshot.component_manifest_available);
        assert!(!snapshot.component_descriptors.is_empty());
    }

    #[test]
    fn missing_project_returns_an_actionable_open_error() {
        let temp = tempfile::tempdir().unwrap();
        let missing = temp.path().join("missing");
        let error = match open_project(&missing) {
            Ok(_) => panic!("missing project must fail to open"),
            Err(error) => error.to_string(),
        };
        assert!(error.contains("could not open editor project"));
        assert!(error.contains(missing.to_str().unwrap()));
    }
}
