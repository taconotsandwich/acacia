use crate::EditorContext;
use acacia_editor_protocol::routes::api;
use serde_json::json;

pub struct EditorLighting;

impl EditorLighting {
    pub fn bake_reflections() -> Result<u64, String> {
        EditorContext::current()?
            .invoke(api::AUTHORING_LIGHTING_BAKE_REFLECTIONS, json!({}))?
            .as_u64()
            .ok_or_else(|| "Lighting bake did not return a job id.".into())
    }

    pub fn bake_scene(profile_path: Option<&str>) -> Result<u64, String> {
        let arguments =
            profile_path.map_or_else(|| json!({}), |profile| json!({"profile": profile}));
        EditorContext::current()?
            .invoke(api::AUTHORING_LIGHTING_BAKE_SCENE, arguments)?
            .as_u64()
            .ok_or_else(|| "Lighting bake did not return a job id.".into())
    }

    pub fn cancel(job_id: u64) -> Result<(), String> {
        EditorContext::current()?
            .invoke(api::DIAGNOSTICS_JOBS_CANCEL, json!({"id": job_id}))
            .map(|_| ())
    }
}
