pub use acacia_editor_protocol::viewport::{GizmoDepthMode, GizmoMarkerShape, SnapSettings};

use crate::{EditorContext, EditorContextError};

impl EditorContext {
    pub fn viewport_snap_settings(&self, id: &str) -> Result<SnapSettings, EditorContextError> {
        let value = self.invoke(
            acacia_editor_protocol::routes::api::EDITOR_WINDOW_VIEWPORT_SNAP_SETTINGS,
            serde_json::json!({"id": id}),
        )?;
        serde_json::from_value(value).map_err(EditorContextError::from_decode_snap_settings)
    }

    pub fn set_viewport_snap_settings(&self, id: &str, settings: SnapSettings) -> Result<(), EditorContextError> {
        self.invoke(
            acacia_editor_protocol::routes::api::EDITOR_WINDOW_VIEWPORT_SNAP_SETTINGS,
            serde_json::json!({"id": id, "value": settings}),
        )
        .map(|_| ())
    }
}
