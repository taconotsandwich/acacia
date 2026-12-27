//! Headless and in-process `PackageRouteHandler` for `acacia-animation2d`
//! authoring routes.

use acacia_animation2d_import::SpriteMeshBakeOptions;
use acacia_editor::host::command_response;
use acacia_editor::host::package_routes::{PackageRouteHandler, no_query};
use acacia_editor::host::route_args::{f32_arg, integer_arg, optional_string_arg, string_arg};
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, routes::PackageRoute,
};

use crate::authoring::{
    AuthoredKeyCurve2D, AuthoringToolMode2D, BoneSetupPatch2D, ChannelKeyEdit2D, ConstraintAuthoringSpec2D,
    SkeletonAuthoringConfigPatch2D, SpriteMeshBakeSpec2D, WeightStrokeDab2D, add_skeleton_2d_bone,
    apply_ffd_vertex_stroke_to_clip_2d, close_skeleton_authoring_tool_2d, configure_skeleton_authoring_tool_2d,
    inspect_skeleton_authoring_state_2d, paint_skin_2d_weight_stroke, poll_skin_mesh_bake, reparent_skeleton_2d_bone,
    scrub_skeletal_clip_preview_2d, set_clip_2d_channel_keys, set_clip_2d_key_curve, set_skeleton_2d_bone_setup,
    submit_skin_mesh_bake, upsert_skeleton_2d_constraint,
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

fn optional_bool_arg(request: &EditorHostRequest, name: &str) -> Result<Option<bool>, EditorHostResponse> {
    match request.arguments.get(name) {
        None | Some(EditorHostValue::Null) => Ok(None),
        Some(EditorHostValue::Bool(v)) => Ok(Some(*v)),
        Some(_) => Err(invalid(format!(
            "Route '{}' expects '{name}' as a boolean.",
            request.api
        ))),
    }
}

fn optional_u64_arg(request: &EditorHostRequest, name: &str) -> Result<Option<u64>, EditorHostResponse> {
    if !request.arguments.contains_key(name) {
        return Ok(None);
    }
    integer_arg::<u64>(request, name).map(Some)
}

fn optional_usize_arg(request: &EditorHostRequest, name: &str) -> Result<Option<usize>, EditorHostResponse> {
    if !request.arguments.contains_key(name) {
        return Ok(None);
    }
    integer_arg::<usize>(request, name).map(Some)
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

fn json_arg(request: &EditorHostRequest, name: &str) -> Result<serde_json::Value, EditorHostResponse> {
    let raw = request
        .arguments
        .get(name)
        .ok_or_else(|| invalid(format!("Route requires '{name}' argument.")))?;
    serde_json::to_value(raw).map_err(|err| invalid(format!("Invalid '{name}' argument: {err}.")))
}

fn dispatch_add_bone(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> Result<EditorHostResponse, EditorHostResponse> {
    let asset_id = string_arg(request, "assetId")?;
    let name = string_arg(request, "name")?;
    let parent = optional_u16_arg(request, "parent")?;
    let length = optional_f32_arg(request, "length")?.unwrap_or(0.0);
    let position = optional_vec2_arg(request, "position")?.unwrap_or([0.0, 0.0]);
    let rotation = optional_f32_arg(request, "rotation")?.unwrap_or(0.0);
    Ok(command_response(
        add_skeleton_2d_bone(session, &asset_id, &name, parent, length, position, rotation),
        None,
    ))
}

fn dispatch_reparent_bone(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> Result<EditorHostResponse, EditorHostResponse> {
    let asset_id = string_arg(request, "assetId")?;
    let bone_index = integer_arg::<u16>(request, "boneIndex")?;
    let parent = optional_u16_arg(request, "parent")?;
    Ok(command_response(
        reparent_skeleton_2d_bone(session, &asset_id, bone_index, parent),
        None,
    ))
}

fn dispatch_set_bone_setup(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> Result<EditorHostResponse, EditorHostResponse> {
    let asset_id = string_arg(request, "assetId")?;
    let bone_index = integer_arg::<u16>(request, "boneIndex")?;
    let patch = BoneSetupPatch2D {
        position: optional_vec2_arg(request, "position")?,
        rotation: optional_f32_arg(request, "rotation")?,
        scale: optional_vec2_arg(request, "scale")?,
        shear: optional_vec2_arg(request, "shear")?,
        length: optional_f32_arg(request, "length")?,
        inherit: optional_string_arg(request, "inherit"),
    };
    Ok(command_response(
        set_skeleton_2d_bone_setup(session, &asset_id, bone_index, &patch),
        None,
    ))
}

fn dispatch_upsert_constraint(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> Result<EditorHostResponse, EditorHostResponse> {
    let asset_id = string_arg(request, "assetId")?;
    let kind = string_arg(request, "kind")?;
    let json = json_arg(request, "constraint")?;
    let spec = ConstraintAuthoringSpec2D::from_kind_and_json(&kind, &json).map_err(invalid)?;
    Ok(command_response(
        upsert_skeleton_2d_constraint(session, &asset_id, &spec),
        None,
    ))
}

fn dispatch_paint_weight_stroke(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> Result<EditorHostResponse, EditorHostResponse> {
    let asset_id = string_arg(request, "assetId")?;
    let slot = integer_arg::<u16>(request, "slot")?;
    let attachment = string_arg(request, "attachment")?;
    let bone_index = integer_arg::<u16>(request, "boneIndex")?;
    let json = json_arg(request, "samples")?;
    let dabs = WeightStrokeDab2D::parse_list(&json).map_err(invalid)?;
    Ok(command_response(
        paint_skin_2d_weight_stroke(session, &asset_id, slot, &attachment, bone_index, &dabs),
        None,
    ))
}

fn dispatch_set_clip_key_curve(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> Result<EditorHostResponse, EditorHostResponse> {
    let asset_id = string_arg(request, "assetId")?;
    let timeline_index = integer_arg::<usize>(request, "timelineIndex")?;
    let key_index = integer_arg::<usize>(request, "keyIndex")?;
    let json = json_arg(request, "curve")?;
    let curve = AuthoredKeyCurve2D::from_json(&json).map_err(invalid)?;
    Ok(command_response(
        set_clip_2d_key_curve(session, &asset_id, timeline_index, key_index, &curve),
        None,
    ))
}

fn dispatch_set_clip_channel_keys(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> Result<EditorHostResponse, EditorHostResponse> {
    let asset_id = string_arg(request, "assetId")?;
    let timeline_index = integer_arg::<usize>(request, "timelineIndex")?;
    let channel_index = integer_arg::<usize>(request, "channelIndex")?;
    let json = json_arg(request, "keys")?;
    let keys = ChannelKeyEdit2D::parse_list(&json).map_err(invalid)?;
    Ok(command_response(
        set_clip_2d_channel_keys(session, &asset_id, timeline_index, channel_index, &keys),
        None,
    ))
}

fn dispatch_edit_ffd_deform(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> Result<EditorHostResponse, EditorHostResponse> {
    let asset_id = string_arg(request, "assetId")?;
    let slot = integer_arg::<u16>(request, "slot")?;
    let attachment = string_arg(request, "attachment")?;
    let key_time = f32_arg(request, None, "keyTime")?;
    let vertex_index = integer_arg::<u16>(request, "vertexIndex")?;
    let delta = optional_vec2_arg(request, "delta")?.ok_or_else(|| invalid("Route requires 'delta' [dx, dy]."))?;
    Ok(command_response(
        apply_ffd_vertex_stroke_to_clip_2d(
            session,
            &asset_id,
            slot,
            &attachment,
            key_time,
            vertex_index,
            glam::Vec2::from_array(delta),
        ),
        None,
    ))
}

fn dispatch_configure_authoring_tool(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> Result<EditorHostResponse, EditorHostResponse> {
    let mode = match optional_string_arg(request, "mode") {
        Some(raw) => Some(AuthoringToolMode2D::from_name(&raw).map_err(invalid)?),
        None => None,
    };
    let clear_bone = optional_bool_arg(request, "clearSelectedBone")?.unwrap_or(false);
    let selected_bone = if clear_bone {
        Some(None)
    } else {
        optional_u16_arg(request, "selectedBone")?.map(Some)
    };
    let patch = SkeletonAuthoringConfigPatch2D {
        opened_asset_id: optional_string_arg(request, "openedAssetId"),
        mode,
        node_id: optional_string_arg(request, "nodeId"),
        skeleton_asset_id: optional_string_arg(request, "skeletonAssetId"),
        skin_asset_id: optional_string_arg(request, "skinAssetId"),
        clip_asset_id: optional_string_arg(request, "clipAssetId"),
        selected_bone,
        slot: optional_u16_arg(request, "slot")?,
        attachment: optional_string_arg(request, "attachment"),
        vertex_index: optional_u16_arg(request, "vertexIndex")?,
        brush_radius: optional_f32_arg(request, "brushRadius")?,
        brush_strength: optional_f32_arg(request, "brushStrength")?,
        pixels_per_unit: optional_f32_arg(request, "pixelsPerUnit")?,
        show_mesh_wireframe: optional_bool_arg(request, "showMeshWireframe")?,
        timeline_index: optional_usize_arg(request, "timelineIndex")?,
        channel_index: optional_usize_arg(request, "channelIndex")?,
        scrub_time: optional_f32_arg(request, "scrubTime")?,
    };
    Ok(command_response(
        configure_skeleton_authoring_tool_2d(session, patch),
        None,
    ))
}

fn dispatch_start_sprite_mesh_bake(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> Result<EditorHostResponse, EditorHostResponse> {
    let skin_asset_id = string_arg(request, "skinAssetId")?;
    let slot = integer_arg::<u16>(request, "slot")?;
    let attachment_name = string_arg(request, "attachment")?;
    let sprite_source = string_arg(request, "spriteSource")?;
    let defaults = SpriteMeshBakeOptions::default();
    let alpha_threshold = if request.arguments.contains_key("alphaThreshold") {
        integer_arg::<u8>(request, "alphaThreshold")?
    } else {
        defaults.alpha_threshold
    };
    let simplify_tolerance = optional_f32_arg(request, "simplifyTolerance")?.unwrap_or(defaults.simplify_tolerance);
    let interior_grid_spacing =
        optional_f32_arg(request, "interiorGridSpacing")?.unwrap_or(defaults.interior_grid_spacing);
    let pixels_per_unit = optional_f32_arg(request, "pixelsPerUnit")?.unwrap_or(defaults.pixels_per_unit);
    let max_influences = optional_usize_arg(request, "maxInfluences")?.unwrap_or(2);
    let spec = SpriteMeshBakeSpec2D {
        skin_asset_id,
        slot,
        attachment_name,
        sprite_source,
        options: SpriteMeshBakeOptions {
            alpha_threshold,
            simplify_tolerance,
            interior_grid_spacing,
            pixels_per_unit,
            ..defaults
        },
        max_influences,
    };
    Ok(command_response(submit_skin_mesh_bake(session, &spec), None))
}

fn dispatch_scrub_clip_preview(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> Result<EditorHostResponse, EditorHostResponse> {
    let clip_id = optional_string_arg(request, "clipAssetId");
    let time = f32_arg(request, None, "time")?;
    Ok(command_response(
        scrub_skeletal_clip_preview_2d(session, clip_id.as_deref(), time),
        None,
    ))
}

fn dispatch(session: &mut EditorSession, route: PackageRoute, request: &EditorHostRequest) -> EditorHostResponse {
    let Some(op) = Animation2DRoute::from_operation(route.operation) else {
        return EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!("Unknown animation2d operation '{}'.", route.operation),
        );
    };
    let result = match op {
        Animation2DRoute::AddBone => dispatch_add_bone(session, request),
        Animation2DRoute::ReparentBone => dispatch_reparent_bone(session, request),
        Animation2DRoute::SetBoneSetup => dispatch_set_bone_setup(session, request),
        Animation2DRoute::UpsertConstraint => dispatch_upsert_constraint(session, request),
        Animation2DRoute::PaintWeightStroke => dispatch_paint_weight_stroke(session, request),
        Animation2DRoute::SetClipKeyCurve => dispatch_set_clip_key_curve(session, request),
        Animation2DRoute::SetClipChannelKeys => dispatch_set_clip_channel_keys(session, request),
        Animation2DRoute::EditFfdDeform => dispatch_edit_ffd_deform(session, request),
        Animation2DRoute::ConfigureAuthoringTool => dispatch_configure_authoring_tool(session, request),
        Animation2DRoute::CloseAuthoringTool => Ok(command_response(close_skeleton_authoring_tool_2d(session), None)),
        Animation2DRoute::StartSpriteMeshBake => dispatch_start_sprite_mesh_bake(session, request),
        Animation2DRoute::PollSpriteMeshBake => Ok(command_response(poll_skin_mesh_bake(session), None)),
        Animation2DRoute::ScrubClipPreview => dispatch_scrub_clip_preview(session, request),
        Animation2DRoute::InspectAuthoringState => optional_u64_arg(request, "sinceRevision").map(|since| {
            EditorHostResponse::success(Some(EditorHostValue::from_json(inspect_skeleton_authoring_state_2d(
                session, since,
            ))))
        }),
    };
    match result {
        Ok(resp) | Err(resp) => resp,
    }
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
}
