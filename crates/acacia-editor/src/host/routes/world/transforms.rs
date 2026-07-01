use acacia_node::Transform2DData;

use crate::{
    host::{
        command_response, f32_arg, object, object_field, quat_arg, string_arg, vec2_arg, vec3_arg,
        EditorHost, EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    },
    state::NodeDimension,
};

impl EditorHost {
    pub(super) fn node_transform_2d_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let Some(node) = self
            .service
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{node_id}' was not found."),
            );
        };
        if node.dimension != NodeDimension::D2 {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                match node.dimension {
                    NodeDimension::General => {
                        "a general node has no transform of any kind".to_string()
                    }
                    NodeDimension::D3 => "3D nodes must be read through GetTransform3D".to_string(),
                    NodeDimension::D2 => unreachable!(),
                },
            );
        }
        let transform = node.transform_2d.clone().unwrap_or_default();
        EditorHostResponse::success(Some(transform_2d_value(&transform)))
    }

    pub(super) fn node_transform_3d_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let Some(node) = self
            .service
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{node_id}' was not found."),
            );
        };
        if node.dimension != NodeDimension::D3 {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                match node.dimension {
                    NodeDimension::General => {
                        "a general node has no transform of any kind".to_string()
                    }
                    NodeDimension::D2 => "2D nodes must be read through GetTransform2D".to_string(),
                    NodeDimension::D3 => unreachable!(),
                },
            );
        }
        let Some((position, rotation, scale)) = node.transform_3d_shape() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "3D node did not expose a 3D transform".to_string(),
            );
        };
        EditorHostResponse::success(Some(transform_value(position, rotation, scale)))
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
            self.service
                .set_node_transform_2d(&node_id, position, rotation, scale),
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
            self.service
                .set_node_transform_3d(&node_id, position, rotation, scale),
            None,
        )
    }
}

fn transform_value(position: [f32; 3], rotation: [f32; 4], scale: [f32; 3]) -> EditorHostValue {
    object([
        ("position", f32_list(position)),
        ("rotation", f32_list(rotation)),
        ("scale", f32_list(scale)),
    ])
}

fn transform_2d_value(transform: &Transform2DData) -> EditorHostValue {
    object([
        ("position", f32_list(transform.position)),
        (
            "rotation",
            EditorHostValue::F64(f64::from(transform.rotation)),
        ),
        ("scale", f32_list(transform.scale)),
    ])
}

fn f32_list<const N: usize>(values: [f32; N]) -> EditorHostValue {
    EditorHostValue::List(
        values
            .into_iter()
            .map(|value| EditorHostValue::F64(f64::from(value)))
            .collect(),
    )
}
