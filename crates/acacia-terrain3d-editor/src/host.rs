//! Host route handlers for `Acacia.Editor.Session.Terrain3D.ApplyBrush` and
//! `Acacia.Editor.Session.Terrain3D.Query`.

use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_editor::host::command_response;
use acacia_editor::host::package_routes::PackageRouteHandler;
use acacia_editor::host::route_args::{bool_arg, f32_arg, integer_arg, optional_string_arg, string_arg, vec3_arg};
use acacia_editor::session::EditorSession;
use acacia_editor::state::{EditorPanelSnapshot, Node};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, routes::PackageRoute,
};
use glam::Vec3;

use crate::brush::{
    BrushCommand, BrushError, BrushOperation, PLAY_REFUSAL_MESSAGE, TerrainQuery, apply_brush, query_terrain,
};
use crate::routes::Terrain3DRoute;

const HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: crate::PACKAGE,
    dispatch,
    query,
};

fn unknown(route: PackageRoute) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        format!("Unknown terrain3d operation '{}'.", route.operation),
    )
}

fn query(
    snapshot: &EditorPanelSnapshot,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    let operation = Terrain3DRoute::from_operation(route.operation)?;
    match operation {
        Terrain3DRoute::Query => Some(execute_query(
            &snapshot.project_path,
            snapshot.world_document_path.as_deref(),
            &snapshot.nodes,
            request,
        )),
        Terrain3DRoute::ApplyBrush => None,
    }
}

fn dispatch(session: &mut EditorSession, route: PackageRoute, request: &EditorHostRequest) -> EditorHostResponse {
    let Some(operation) = Terrain3DRoute::from_operation(route.operation) else {
        return unknown(route);
    };
    match operation {
        Terrain3DRoute::ApplyBrush => dispatch_apply_brush(session, request),
        Terrain3DRoute::Query => {
            let snapshot = session.snapshot();
            execute_query(
                &snapshot.project_path,
                snapshot.world_document_path.as_deref(),
                &snapshot.nodes,
                request,
            )
        }
    }
}

fn execute_query(
    project_path: &str,
    world_document_path: Option<&str>,
    nodes: &[Arc<Node>],
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let query = match parse_terrain_query(request) {
        Ok(query) => query,
        Err(response) => return response,
    };
    match query_terrain(project_path, world_document_path, nodes, &query) {
        Ok(None) => {
            let mut result = BTreeMap::new();
            result.insert("hit".to_owned(), EditorHostValue::Bool(false));
            EditorHostResponse::success(Some(EditorHostValue::Object(result)))
        }
        Ok(Some(hit)) => {
            let mut result = BTreeMap::new();
            result.insert("hit".to_owned(), EditorHostValue::Bool(true));
            result.insert(
                "position".to_owned(),
                EditorHostValue::List(vec![
                    EditorHostValue::F64(f64::from(hit.position.x)),
                    EditorHostValue::F64(f64::from(hit.position.y)),
                    EditorHostValue::F64(f64::from(hit.position.z)),
                ]),
            );
            result.insert(
                "normal".to_owned(),
                EditorHostValue::List(vec![
                    EditorHostValue::F64(f64::from(hit.normal.x)),
                    EditorHostValue::F64(f64::from(hit.normal.y)),
                    EditorHostValue::F64(f64::from(hit.normal.z)),
                ]),
            );
            result.insert("distance".to_owned(), EditorHostValue::F64(f64::from(hit.distance)));
            result.insert("height".to_owned(), EditorHostValue::F64(f64::from(hit.height)));
            EditorHostResponse::success(Some(EditorHostValue::Object(result)))
        }
        Err(BrushError::InvalidArguments(message)) => {
            EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message)
        }
        Err(BrushError::State(message)) => EditorHostResponse::error(EditorHostErrorKind::State, message),
        Err(BrushError::Project(error)) => EditorHostResponse::error(EditorHostErrorKind::State, error.to_string()),
    }
}

fn parse_terrain_query(request: &EditorHostRequest) -> Result<TerrainQuery, EditorHostResponse> {
    let node_id = string_arg(request, "node")?;
    if node_id.trim().is_empty() {
        return Err(invalid(request, "argument 'node' must not be empty"));
    }
    let origin = Vec3::from_array(vec3_arg(request, None, "origin")?);
    if !origin.is_finite() {
        return Err(invalid(request, "argument 'origin' must contain only finite numbers"));
    }
    let direction = Vec3::from_array(vec3_arg(request, None, "direction")?);
    if !direction.is_finite() || direction.length_squared() <= 1e-12 {
        return Err(invalid(
            request,
            "argument 'direction' must be a non-zero finite vector",
        ));
    }
    let max_distance = match request.arguments.get("maxDistance") {
        None | Some(EditorHostValue::Null) => f32::INFINITY,
        Some(_) => {
            let value = finite_f32_arg(request, "maxDistance")?;
            if value <= 0.0 {
                return Err(invalid(
                    request,
                    "argument 'maxDistance' must be a positive finite number",
                ));
            }
            value
        }
    };
    Ok(TerrainQuery {
        node_id,
        origin,
        direction,
        max_distance,
    })
}

fn dispatch_apply_brush(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    if session.play_session_state().is_active() || session.play_backend_active() {
        return EditorHostResponse::error(EditorHostErrorKind::State, PLAY_REFUSAL_MESSAGE);
    }
    let command = match parse_brush_command(request) {
        Ok(command) => command,
        Err(response) => return response,
    };
    command_response(apply_brush(session, &command), None)
}

fn parse_brush_command(request: &EditorHostRequest) -> Result<BrushCommand, EditorHostResponse> {
    let node_id = string_arg(request, "node")?;
    if node_id.trim().is_empty() {
        return Err(invalid(request, "argument 'node' must not be empty"));
    }
    let op_name = string_arg(request, "operation")?;
    let position = Vec3::from_array(vec3_arg(request, None, "position")?);
    if !position.is_finite() {
        return Err(invalid(request, "argument 'position' must contain only finite numbers"));
    }
    let radius = f32_arg(request, None, "radius")?;
    if !radius.is_finite() || radius <= 0.0 {
        return Err(invalid(request, "argument 'radius' must be a positive finite number"));
    }
    let label = optional_string_arg(request, "label");

    let operation = match op_name.as_str() {
        "setHeight" => {
            let height = finite_f32_arg(request, "height")?;
            BrushOperation::SetHeight { height }
        }
        "addHeight" => {
            let delta = finite_f32_arg(request, "delta")?;
            let falloff = non_negative_f32_arg(request, "falloff")?;
            BrushOperation::AddHeight { delta, falloff }
        }
        "smooth" => {
            let strength = unit_f32_arg(request, "strength")?;
            let falloff = optional_non_negative_f32_arg(request, "falloff", 2.0)?;
            BrushOperation::Smooth { strength, falloff }
        }
        "flatten" => {
            let target_height = finite_f32_arg(request, "targetHeight")?;
            let strength = unit_f32_arg(request, "strength")?;
            let falloff = optional_non_negative_f32_arg(request, "falloff", 1.0)?;
            BrushOperation::Flatten {
                target_height,
                strength,
                falloff,
            }
        }
        "paint" => {
            let layer_index = integer_arg::<i32>(request, "layerIndex")?;
            if layer_index < 0 {
                return Err(invalid(
                    request,
                    format!("argument 'layerIndex' must be non-negative, got {layer_index}"),
                ));
            }
            let strength = unit_f32_arg(request, "strength")?;
            let falloff = non_negative_f32_arg(request, "falloff")?;
            BrushOperation::Paint {
                layer_index: layer_index as usize,
                strength,
                falloff,
            }
        }
        "setHole" => {
            let is_hole = bool_arg(request, "isHole")?;
            BrushOperation::SetHole { is_hole }
        }
        other => {
            return Err(invalid(request, format!("unknown terrain3d brush operation '{other}'")));
        }
    };

    Ok(BrushCommand {
        node_id,
        operation,
        position,
        radius,
        label,
    })
}

fn finite_f32_arg(request: &EditorHostRequest, name: &str) -> Result<f32, EditorHostResponse> {
    let value = f32_arg(request, None, name)?;
    if !value.is_finite() {
        return Err(invalid(request, format!("argument '{name}' must be finite")));
    }
    Ok(value)
}

fn non_negative_f32_arg(request: &EditorHostRequest, name: &str) -> Result<f32, EditorHostResponse> {
    let value = finite_f32_arg(request, name)?;
    if value < 0.0 {
        return Err(invalid(
            request,
            format!("argument '{name}' must be non-negative finite"),
        ));
    }
    Ok(value)
}

fn optional_non_negative_f32_arg(
    request: &EditorHostRequest,
    name: &str,
    default: f32,
) -> Result<f32, EditorHostResponse> {
    match request.arguments.get(name) {
        None | Some(acacia_editor_protocol::EditorHostValue::Null) => Ok(default),
        Some(_) => non_negative_f32_arg(request, name),
    }
}

fn unit_f32_arg(request: &EditorHostRequest, name: &str) -> Result<f32, EditorHostResponse> {
    let value = finite_f32_arg(request, name)?;
    if !(0.0..=1.0).contains(&value) {
        return Err(invalid(
            request,
            format!("argument '{name}' must be a finite number in [0, 1]"),
        ));
    }
    Ok(value)
}

fn invalid(request: &EditorHostRequest, detail: impl std::fmt::Display) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::InvalidArguments,
        format!("Route '{}': {detail}.", request.api),
    )
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
}
