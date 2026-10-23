pub use acacia_editor_protocol::viewport::SnapSettings;

use crate::EditorContext;

impl EditorContext {
    pub fn viewport_snap_settings(&self, id: &str) -> Result<SnapSettings, String> {
        let value = self.invoke(
            acacia_editor_protocol::routes::api::VIEWPORTS_VIEWPORT_SNAP_SETTINGS,
            serde_json::json!({"id": id}),
        )?;
        serde_json::from_value(value).map_err(|error| format!("Invalid snap settings: {error}"))
    }

    pub fn set_viewport_snap_settings(
        &self,
        id: &str,
        settings: SnapSettings,
    ) -> Result<(), String> {
        self.invoke(
            acacia_editor_protocol::routes::api::VIEWPORTS_VIEWPORT_SNAP_SETTINGS,
            serde_json::json!({"id": id, "value": settings}),
        )
        .map(|_| ())
    }
}
