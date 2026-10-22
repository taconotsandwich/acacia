use std::path::Path;

use serde::Serialize;

use super::ManagedEditorLoadError;

mod store;
pub(crate) use store::{read as read_rust_window_state, write as write_rust_window_state};
pub(crate) type WindowStateRead = Result<(serde_json::Value, Vec<String>), String>;

/// One project's managed window state; supplied explicitly to each startup session.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorWindowStateLocation {
    pub project_identity: String,
    pub file: String,
    /// The host owns the one report for an envelope it already rejected.
    pub(crate) ignore_saved_state: bool,
}

impl EditorWindowStateLocation {
    pub fn for_project(
        paths: &acacia_paths::AcaciaPaths,
        project: &Path,
    ) -> Result<Self, ManagedEditorLoadError> {
        let file = paths
            .project_state_dir(project)
            .join("editor")
            .join("window-state.bin");
        if !file.is_absolute() {
            return Err(ManagedEditorLoadError::Project(
                "Editor window state paths must be absolute".into(),
            ));
        }
        let file = file
            .to_str()
            .ok_or_else(|| {
                ManagedEditorLoadError::Project(
                    "Managed editor window state paths must be UTF-8".into(),
                )
            })?
            .to_owned();
        Ok(Self {
            project_identity: acacia_paths::project_path_key(project),
            file,
            ignore_saved_state: false,
        })
    }
}
