use crate::host::{
    f32_list_arg, nav_bake_report_value, optional_f32_arg, u32_list_arg, EditorHost,
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

impl EditorHost {
    /// Bake a navmesh from triangle geometry supplied by the agent. Requires a
    /// runtime backend with navigation support, but no active play session.
    #[cfg(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    ))]
    pub(super) fn bake_navmesh_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let Some(vertices) = f32_list_arg(request, "vertices") else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Bake requires a 'vertices' list of numbers (flat x, y, z triples).",
            );
        };
        let Some(indices) = u32_list_arg(request, "indices") else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Bake requires an 'indices' list of non-negative integers (3 per triangle).",
            );
        };
        let params = crate::play::NavBakeParams {
            cell_size: optional_f32_arg(request, "cellSize"),
            cell_height: optional_f32_arg(request, "cellHeight"),
            agent_radius: optional_f32_arg(request, "agentRadius"),
            agent_height: optional_f32_arg(request, "agentHeight"),
            agent_step_height: optional_f32_arg(request, "agentStepHeight"),
            agent_max_slope_degrees: optional_f32_arg(request, "agentMaxSlopeDegrees"),
            two_sided_surfaces: request
                .arguments
                .get("twoSided")
                .and_then(EditorHostValue::as_bool),
        };
        let Some(backend) = self.play_backend.as_mut() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No play backend is installed.",
            );
        };
        match backend.bake_navmesh(&vertices, &indices, &params) {
            Ok(report) => EditorHostResponse::success(Some(nav_bake_report_value(&report))),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Navmesh bake failed: {err}"),
            ),
        }
    }
}
