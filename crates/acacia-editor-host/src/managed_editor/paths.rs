use std::path::Path;

pub(super) use acacia_editor::project::resolve_editor_dotnet_dir as resolve_dotnet_dir;

/// The plugin assemblies the managed editor session loads, by level: the
/// `ACACIA_EDITOR_PLUGIN_ASSEMBLIES` packages, in order, and the open
/// project's script assembly, whose `ComponentEditor<T>`s win over theirs.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct EditorPluginPaths {
    pub(super) packages: Vec<String>,
    pub(super) project: Option<String>,
    pub(super) state: Option<super::EditorWindowStateLocation>,
}

impl EditorPluginPaths {
    /// The form the managed bootstrap reads.
    pub(super) fn to_json(&self) -> String {
        serde_json::json!({ "packages": self.packages, "project": self.project, "state": self.state }).to_string()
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
        state: None,
    }
}
