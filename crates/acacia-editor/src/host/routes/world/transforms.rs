use crate::host::{
    command_response, f32_arg, object_field, quat_arg, queries::world as snapshot_queries,
    string_arg, vec2_arg, vec3_arg,
};
use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};

impl EditorSession {
    /// Delegates to the snapshot answer so the session surface and the
    /// snapshot-handle surface cannot report different transforms.
    pub(super) fn node_transform_2d_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        snapshot_queries::node_transform_2d(&self.snapshot(), request)
    }

    pub(super) fn node_transform_3d_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        snapshot_queries::node_transform_3d(&self.snapshot(), request)
    }

    pub(super) fn set_node_transform_2d_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let Some(transform) = request.arguments.get("transform").and_then(object_field) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires object argument 'transform'.",
                    request.api
                ),
            );
        };
        let position = match vec2_arg(request, Some(transform), "position") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let rotation = match f32_arg(request, Some(transform), "rotation") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let scale = match vec2_arg(request, Some(transform), "scale") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(
            self.set_node_transform_2d(&node_id, position, rotation, scale),
            None,
        )
    }

    pub(super) fn set_node_transform_3d_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let Some(transform) = request.arguments.get("transform").and_then(object_field) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires object argument 'transform'.",
                    request.api
                ),
            );
        };
        let position = match vec3_arg(request, Some(transform), "position") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let rotation = match quat_arg(request, Some(transform), "rotation") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let scale = match vec3_arg(request, Some(transform), "scale") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(
            self.set_node_transform_3d(&node_id, position, rotation, scale),
            None,
        )
    }
}
