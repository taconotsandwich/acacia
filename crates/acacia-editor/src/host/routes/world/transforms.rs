use crate::host::{
    queries::world as snapshot_queries,
    route_args::{f32_arg, object_arg, quat_arg, string_arg, vec2_arg, vec3_arg},
    values::command_response,
};
use crate::session::{EditorCommandResult, EditorSession};
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue};
use std::collections::BTreeMap;

fn parse_node_transform_route(
    request: &EditorHostRequest,
    apply: impl FnOnce(&str, &BTreeMap<String, EditorHostValue>) -> Result<EditorCommandResult, EditorHostResponse>,
) -> EditorHostResponse {
    let node_id = match string_arg(request, "node") {
        Ok(node_id) => node_id,
        Err(response) => return response,
    };
    let transform = match object_arg(request, "transform") {
        Ok(transform) => transform,
        Err(response) => return response,
    };
    match apply(&node_id, transform) {
        Ok(result) => command_response(result, None),
        Err(response) => response,
    }
}

impl EditorSession {
    /// Delegates to the snapshot answer so the session surface and the
    /// snapshot-handle surface cannot report different transforms.
    pub(super) fn node_transform_2d_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        snapshot_queries::node_transform_2d(&self.snapshot(), request)
    }

    pub(super) fn node_transform_3d_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        snapshot_queries::node_transform_3d(&self.snapshot(), request)
    }

    pub(super) fn set_node_transform_2d_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        parse_node_transform_route(request, |node_id, transform| {
            let position = vec2_arg(request, Some(transform), "position")?;
            let rotation = f32_arg(request, Some(transform), "rotation")?;
            let scale = vec2_arg(request, Some(transform), "scale")?;
            Ok(self.set_node_transform_2d(node_id, position, rotation, scale))
        })
    }

    pub(super) fn set_node_transform_3d_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        parse_node_transform_route(request, |node_id, transform| {
            let position = vec3_arg(request, Some(transform), "position")?;
            let rotation = quat_arg(request, Some(transform), "rotation")?;
            let scale = vec3_arg(request, Some(transform), "scale")?;
            Ok(self.set_node_transform_3d(node_id, position, rotation, scale))
        })
    }
}
