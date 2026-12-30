use std::path::{Path, PathBuf};

/// The managed editor build this process loads. A test build first installs
/// the overrides the test harness staged, as an editor entry point installs
/// the user's, so every test in the process loads the same build.
pub(super) fn resolve_dotnet_dir() -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-support"))]
    super::fixture::install_harness_overrides();
    acacia_editor::project::resolve_editor_dotnet_dir()
}

/// The plugin assemblies the managed editor session loads, by level: the
/// `ACACIA_EDITOR_PLUGIN_ASSEMBLIES` packages, in order, and the open
/// project's script assembly, whose `ComponentEditor<T>`s win over theirs.
/// `engine_packages` are the engine packages the open project enables; the
/// session leaves out the editor surfaces other engine packages own.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct EditorPluginPaths {
    pub(super) packages: Vec<String>,
    pub(super) project: Option<String>,
    pub(super) project_identity: Option<String>,
    pub(super) saved_windows: Option<Vec<super::window_state::ManagedWindowState>>,
    pub(super) engine_packages: Vec<String>,
}

impl EditorPluginPaths {
    /// The form the managed bootstrap reads, with the grace the session's
    /// work gets to end once its code begins to unload.
    pub(super) fn to_json(&self) -> String {
        serde_json::json!({
            "packages": self.packages,
            "project": self.project,
            "projectIdentity": self.project_identity,
            "savedWindows": self.saved_windows,
            "enginePackages": self.engine_packages,
            "cancelGraceMilliseconds": crate::agentic::jobs::CANCEL_GRACE.as_millis(),
        })
        .to_string()
    }
}

/// `project_assembly` is the open project's freshly built script assembly,
/// once it exists; loading it is what lets editor extensions authored in
/// project scripts register Managed-menu items once Build Scripts has run
/// (see `reload_managed_editor_declarations_after_build`).
pub(super) fn editor_plugin_paths(project_assembly: Option<&Path>) -> EditorPluginPaths {
    let packages = std::env::var_os("ACACIA_EDITOR_PLUGIN_ASSEMBLIES")
        .map(|value| {
            std::env::split_paths(&value)
                .map(|path| path.to_string_lossy().to_string())
                .filter(|path| !path.trim().is_empty())
                .collect()
        })
        .unwrap_or_default();
    let project = project_assembly
        .filter(|path| path.is_file())
        .map(|path| path.to_string_lossy().to_string());
    EditorPluginPaths {
        packages,
        project,
        project_identity: None,
        saved_windows: None,
        engine_packages: Vec::new(),
    }
}
