use crate::EditorContext;
use acacia_editor_protocol::routes::api;
use serde_json::json;

pub struct EditorLighting;

impl EditorLighting {
    pub fn bake_reflections() -> Result<u64, String> {
        EditorContext::current()?
            .invoke(api::LIGHTING_BAKE_REFLECTIONS, json!({}))?
            .as_u64()
            .ok_or_else(|| "Lighting bake did not return a job id.".into())
    }

    pub fn cancel(job_id: u64) -> Result<(), String> {
        EditorContext::current()?
            .invoke(api::SESSION_JOBS_CANCEL, json!({"id": job_id}))
            .map(|_| ())
    }
}
