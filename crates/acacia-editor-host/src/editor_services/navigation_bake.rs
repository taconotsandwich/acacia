use acacia_editor::host::{command_response, nav_bake_request};
use acacia_editor::session::{EditorCommandResult, EditorRefreshHint};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, routes::job_start_value,
};

use super::EditorServices;

impl EditorServices {
    /// `Navigation.Bake`: bake in a play child of its own, so a large bake holds
    /// up nothing else, and answer at once with the job's id.
    pub(crate) fn bake_navmesh_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        let bake = match nav_bake_request(request) {
            Ok(bake) => bake,
            Err(response) => return response,
        };
        let Some(job) = self
            .background
            .request_navmesh_bake(&mut self.session.borrow_mut(), bake)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "Background work is shut down.",
            );
        };
        let message = "Baking a navmesh.".to_string();
        let value = job_start_value(Some(job.as_u64()), message.clone());
        command_response(
            EditorCommandResult::succeeded(message, "navigation", vec![EditorRefreshHint::Jobs]),
            Some(value),
        )
    }
}
