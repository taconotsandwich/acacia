use std::path::Path;

use serde::{Deserialize, Serialize};

use super::ManagedEditorLoadError;

mod store;
pub(crate) use store::{
    read as read_rust_window_state, read_project as read_project_window_state, write as write_rust_window_state,
    write_managed as write_managed_window_state,
};
pub(crate) type WindowStateRead = Result<(serde_json::Value, Vec<String>), String>;

/// One project's window-state storage owned by the host (`window_state/store.rs`).
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorWindowStateLocation {
    pub project_identity: String,
    pub file: String,
}

impl EditorWindowStateLocation {
    pub fn for_project(paths: &acacia_paths::AcaciaPaths, project: &Path) -> Result<Self, ManagedEditorLoadError> {
        let file = paths.project_state_dir(project).join("editor").join("window-state.bin");
        if !file.is_absolute() {
            return Err(ManagedEditorLoadError::Project(
                "Editor window state paths must be absolute".into(),
            ));
        }
        let file = file
            .to_str()
            .ok_or_else(|| ManagedEditorLoadError::Project("Managed editor window state paths must be UTF-8".into()))?
            .to_owned();
        Ok(Self {
            project_identity: acacia_paths::project_path_key(project),
            file,
        })
    }
}

/// One project's window-state storage paired with the managed (`CoreClr`)
/// window states already read from it through [`read_project_window_state`].
#[derive(Clone, Debug, PartialEq)]
pub struct ManagedWindowStateInput {
    pub location: EditorWindowStateLocation,
    pub(crate) saved_windows: Vec<ManagedWindowState>,
}

impl ManagedWindowStateInput {
    /// Read `location` through the shared single-pass project window-state
    /// reader and return the location paired with its decoded managed windows.
    #[cfg(test)]
    pub(crate) fn load(location: EditorWindowStateLocation) -> Self {
        let state = read_project_window_state(&location, super::ExtensionProvider::Linked.state_name());
        Self {
            location,
            saved_windows: state.managed_windows,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SavedWindowSize {
    pub(crate) width: f32,
    pub(crate) height: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SavedWindowMaxSize {
    pub(crate) width: Option<f32>,
    pub(crate) height: Option<f32>,
}

/// Base `EditorWindow` properties persisted in the unified window-state entry payload.
/// For C# windows, each field is present only when changed after construction.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SavedWindowProperties {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) min_size: Option<SavedWindowSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) max_size: Option<SavedWindowMaxSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) has_unsaved_changes: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) update_interval_ticks: Option<i64>,
}

impl SavedWindowProperties {
    pub(crate) fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.min_size.is_none()
            && self.max_size.is_none()
            && self.has_unsaved_changes.is_none()
            && self.update_interval_ticks.is_none()
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if self
            .title
            .as_ref()
            .is_some_and(|title| title.encode_utf16().count() > 4096)
        {
            return Err("Invalid window title".into());
        }
        if let Some(min) = &self.min_size
            && (!min.width.is_finite() || !min.height.is_finite())
        {
            return Err("Invalid window minimum size".into());
        }
        if let Some(max) = &self.max_size
            && (max.width.is_some_and(|width| !width.is_finite())
                || max.height.is_some_and(|height| !height.is_finite()))
        {
            return Err("Invalid window maximum size".into());
        }
        if self.update_interval_ticks.is_some_and(|ticks| ticks <= 0) {
            return Err("Invalid window update interval".into());
        }
        Ok(())
    }
}

/// One C# (`CoreClr`) window state exchanged in memory between host and `EditorPluginBootstrap`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ManagedWindowState {
    pub(crate) id: String,
    pub(crate) declaration_id: String,
    pub(crate) type_name: String,
    #[serde(with = "base64_bytes")]
    pub(crate) payload: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) properties: Option<SavedWindowProperties>,
}

mod base64_bytes {
    use base64::Engine as _;
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&base64::engine::general_purpose::STANDARD.encode(bytes))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let encoded = String::deserialize(deserializer)?;
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(serde::de::Error::custom)
    }
}
