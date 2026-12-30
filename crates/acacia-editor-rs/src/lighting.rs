use crate::{EditorContext, EditorContextError};
use acacia_editor_protocol::routes::api;
use serde::{Deserialize, Deserializer};
use serde_json::json;

fn required_nullable_string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(deserializer)
}

/// The job a route started, as `observe` and the editor's Tasks panel name it.
/// `job_id` is `None` when the work finished before the route answered.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditorJobStart {
    #[serde(deserialize_with = "required_nullable_string")]
    pub job_id: Option<String>,
    pub message: String,
}

/// Why an [`EditorLighting`] bake request failed.
#[derive(Debug, thiserror::Error)]
pub enum EditorLightingError {
    #[error("{0}")]
    EditorContext(#[from] EditorContextError),
    #[error("invalid lighting job start response: {0}")]
    DecodeResponse(#[source] serde_json::Error),
}

pub struct EditorLighting;

impl EditorLighting {
    pub fn bake_reflections() -> Result<EditorJobStart, EditorLightingError> {
        let response = EditorContext::current()?.invoke(api::EDITOR_SESSION_LIGHTING_BAKE_REFLECTIONS, json!({}))?;
        serde_json::from_value(response).map_err(EditorLightingError::DecodeResponse)
    }

    pub fn bake_scene(profile_path: Option<&str>) -> Result<EditorJobStart, EditorLightingError> {
        let arguments = profile_path.map_or_else(|| json!({}), |profile| json!({"profile": profile}));
        let response = EditorContext::current()?.invoke(api::PROJECT_LIGHTING_BAKE, arguments)?;
        serde_json::from_value(response).map_err(EditorLightingError::DecodeResponse)
    }
}
