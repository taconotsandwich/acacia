use crate::host::{nav_bake_message, nav_bake_report_value, nav_bake_request};
use crate::session::EditorSession;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, routes::job_finished_value,
};

impl EditorSession {
    /// Bake a navmesh from triangle geometry supplied by the agent. Requires a
    /// runtime backend with navigation support, but no active play session. A
    /// bare session bakes before it answers, so the job is already over.
    #[cfg(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    ))]
    pub(super) fn bake_navmesh_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let bake = match nav_bake_request(request) {
            Ok(bake) => bake,
            Err(response) => return response,
        };
        match self.bake_navmesh(&bake.vertices, &bake.indices, &bake.params) {
            Ok(report) => EditorHostResponse::success(Some(job_finished_value(
                nav_bake_message(&report),
                nav_bake_report_value(&report),
            ))),
            Err(message) => EditorHostResponse::error(EditorHostErrorKind::State, message),
        }
    }
}
