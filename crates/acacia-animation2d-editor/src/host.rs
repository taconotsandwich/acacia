//! Headless and in-process `PackageRouteHandler` for `acacia-animation2d`
//! authoring routes.

use acacia_editor::host::command_response;
use acacia_editor::host::package_routes::{PackageRouteHandler, no_query};
use acacia_editor::host::route_args::{f32_arg, integer_arg, optional_string_arg, string_arg};
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, routes::PackageRoute};

use crate::authoring::{
    BoneSetupPatch2D, ConstraintAuthoringSpec2D, WeightStrokeDab2D, add_skeleton_2d_bone, paint_skin_2d_weight_stroke,
    reparent_skeleton_2d_bone, set_skeleton_2d_bone_setup, upsert_skeleton_2d_constraint,
};
use crate::routes::Animation2DRoute;

const HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: "acacia-animation2d",
    dispatch,
    query: no_query,
};

fn invalid(message: impl Into<String>) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message.into())
}

fn optional_vec2_arg(request: &EditorHostRequest, name: &str) -> Result<Option<[f32; 2]>, EditorHostResponse> {
    let Some(raw) = request.arguments.get(name) else {
        return Ok(None);
    };
    let json = serde_json::to_value(raw)
        .map_err(|err| invalid(format!("Route '{}' cannot read '{name}': {err}.", request.api)))?;
    let Some(arr) = json.as_array() else {
        return Err(invalid(format!("Route '{}' expects '{name}' as [x, y].", request.api)));
    };
    if arr.len() != 2 {
        return Err(invalid(format!(
            "Route '{}' expects '{name}' with 2 numbers.",
            request.api
        )));
    }
    let x = arr[0]
        .as_f64()
        .ok_or_else(|| invalid(format!("Route '{}' expects finite numbers in '{name}'.", request.api)))?
        as f32;
    let y = arr[1]
        .as_f64()
        .ok_or_else(|| invalid(format!("Route '{}' expects finite numbers in '{name}'.", request.api)))?
        as f32;
    if !x.is_finite() || !y.is_finite() {
        return Err(invalid(format!(
            "Route '{}' expects finite numbers in '{name}'.",
            request.api
        )));
    }
    Ok(Some([x, y]))
}

fn optional_u16_arg(request: &EditorHostRequest, name: &str) -> Result<Option<u16>, EditorHostResponse> {
    if !request.arguments.contains_key(name) {
        return Ok(None);
    }
    integer_arg::<u16>(request, name).map(Some)
}

fn optional_f32_arg(request: &EditorHostRequest, name: &str) -> Result<Option<f32>, EditorHostResponse> {
    if !request.arguments.contains_key(name) {
        return Ok(None);
    }
    f32_arg(request, None, name).map(Some)
}

fn dispatch(session: &mut EditorSession, route: PackageRoute, request: &EditorHostRequest) -> EditorHostResponse {
    let Some(op) = Animation2DRoute::from_operation(route.operation) else {
        return EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!("Unknown animation2d operation '{}'.", route.operation),
        );
    };
    match op {
        Animation2DRoute::AddBone => {
            let asset_id = match string_arg(request, "assetId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let name = match string_arg(request, "name") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let parent = match optional_u16_arg(request, "parent") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let length = match optional_f32_arg(request, "length") {
                Ok(v) => v.unwrap_or(0.0),
                Err(r) => return r,
            };
            let position = match optional_vec2_arg(request, "position") {
                Ok(v) => v.unwrap_or([0.0, 0.0]),
                Err(r) => return r,
            };
            let rotation = match optional_f32_arg(request, "rotation") {
                Ok(v) => v.unwrap_or(0.0),
                Err(r) => return r,
            };
            command_response(
                add_skeleton_2d_bone(session, &asset_id, &name, parent, length, position, rotation),
                None,
            )
        }
        Animation2DRoute::ReparentBone => {
            let asset_id = match string_arg(request, "assetId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let bone_index = match integer_arg::<u16>(request, "boneIndex") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let parent = match optional_u16_arg(request, "parent") {
                Ok(v) => v,
                Err(r) => return r,
            };
            command_response(reparent_skeleton_2d_bone(session, &asset_id, bone_index, parent), None)
        }
        Animation2DRoute::SetBoneSetup => {
            let asset_id = match string_arg(request, "assetId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let bone_index = match integer_arg::<u16>(request, "boneIndex") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let patch = BoneSetupPatch2D {
                position: match optional_vec2_arg(request, "position") {
                    Ok(v) => v,
                    Err(r) => return r,
                },
                rotation: match optional_f32_arg(request, "rotation") {
                    Ok(v) => v,
                    Err(r) => return r,
                },
                scale: match optional_vec2_arg(request, "scale") {
                    Ok(v) => v,
                    Err(r) => return r,
                },
                shear: match optional_vec2_arg(request, "shear") {
                    Ok(v) => v,
                    Err(r) => return r,
                },
                length: match optional_f32_arg(request, "length") {
                    Ok(v) => v,
                    Err(r) => return r,
                },
                inherit: optional_string_arg(request, "inherit"),
            };
            command_response(set_skeleton_2d_bone_setup(session, &asset_id, bone_index, &patch), None)
        }
        Animation2DRoute::UpsertConstraint => {
            let asset_id = match string_arg(request, "assetId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let kind = match string_arg(request, "kind") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let Some(raw_constraint) = request.arguments.get("constraint") else {
                return invalid("Route requires 'constraint' object.");
            };
            let json = match serde_json::to_value(raw_constraint) {
                Ok(v) => v,
                Err(err) => return invalid(format!("Invalid 'constraint' argument: {err}.")),
            };
            let spec = match ConstraintAuthoringSpec2D::from_kind_and_json(&kind, &json) {
                Ok(s) => s,
                Err(msg) => return invalid(msg),
            };
            command_response(upsert_skeleton_2d_constraint(session, &asset_id, &spec), None)
        }
        Animation2DRoute::PaintWeightStroke => {
            let asset_id = match string_arg(request, "assetId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let slot = match integer_arg::<u16>(request, "slot") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let attachment = match string_arg(request, "attachment") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let bone_index = match integer_arg::<u16>(request, "boneIndex") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let Some(raw_samples) = request.arguments.get("samples") else {
                return invalid("Route requires 'samples' list.");
            };
            let json = match serde_json::to_value(raw_samples) {
                Ok(v) => v,
                Err(err) => return invalid(format!("Invalid 'samples' argument: {err}.")),
            };
            let dabs = match WeightStrokeDab2D::parse_list(&json) {
                Ok(d) => d,
                Err(msg) => return invalid(msg),
            };
            command_response(
                paint_skin_2d_weight_stroke(session, &asset_id, slot, &attachment, bone_index, &dabs),
                None,
            )
        }
    }
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
}
