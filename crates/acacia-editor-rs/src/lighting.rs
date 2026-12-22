use std::fmt;

use crate::{EditorContext, EditorContextError};
use acacia_editor_protocol::routes::api;
use serde_json::json;

/// Why an [`EditorLighting`] bake request failed.
#[derive(Debug)]
pub enum EditorLightingError {
    EditorContext(EditorContextError),
}

impl fmt::Display for EditorLightingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EditorContext(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for EditorLightingError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorContext(error) => Some(error),
        }
    }
}

impl From<EditorContextError> for EditorLightingError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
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
