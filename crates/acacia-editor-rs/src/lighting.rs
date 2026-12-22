use crate::{EditorContext, EditorContextError};
use acacia_editor_protocol::routes::api;
use serde_json::json;

/// Why an [`EditorLighting`] bake or cancel request failed.
#[derive(Debug, thiserror::Error)]
pub enum EditorLightingError {
    #[error("{0}")]
    EditorContext(#[from] EditorContextError),
    #[error("Lighting bake did not return a job id.")]
    MissingJobId,
}

pub struct EditorLighting;

impl EditorLighting {
    pub fn bake_reflections() -> Result<u64, EditorLightingError> {
        EditorContext::current()?
            .invoke(api::EDITOR_SESSION_LIGHTING_BAKE_REFLECTIONS, json!({}))?
            .as_u64()
            .ok_or(EditorLightingError::MissingJobId)
    }

    pub fn bake_scene(profile_path: Option<&str>) -> Result<u64, EditorLightingError> {
        let arguments = profile_path.map_or_else(|| json!({}), |profile| json!({"profile": profile}));
        EditorContext::current()?
            .invoke(api::PROJECT_LIGHTING_BAKE, arguments)?
            .as_u64()
            .ok_or(EditorLightingError::MissingJobId)
    }

    pub fn cancel(job_id: u64) -> Result<(), EditorLightingError> {
        EditorContext::current()?
            .invoke(api::EDITOR_SESSION_DIAGNOSTICS_CANCEL_JOB, json!({"id": job_id}))
            .map(|_| ())
            .map_err(Into::into)
    }
}
