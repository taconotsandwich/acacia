use crate::{EditorContext, EditorContextError};
use acacia_editor_protocol::routes::api;
use serde_json::json;

/// Why an [`EditorLighting`] bake request failed.
#[derive(Debug, thiserror::Error)]
pub enum EditorLightingError {
    #[error("{0}")]
    EditorContext(#[from] EditorContextError),
}

pub struct EditorLighting;

impl EditorLighting {
    pub fn bake_reflections() -> Result<(), EditorLightingError> {
        EditorContext::current()?.invoke(api::EDITOR_SESSION_LIGHTING_BAKE_REFLECTIONS, json!({}))?;
        Ok(())
    }

    pub fn bake_scene(profile_path: Option<&str>) -> Result<(), EditorLightingError> {
        let arguments = profile_path.map_or_else(|| json!({}), |profile| json!({"profile": profile}));
        EditorContext::current()?.invoke(api::PROJECT_LIGHTING_BAKE, arguments)?;
        Ok(())
    }
}
