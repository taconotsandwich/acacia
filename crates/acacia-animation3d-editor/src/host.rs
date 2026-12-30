use std::path::Path;

#[cfg(feature = "graph")]
use acacia_animation_core::{PlayStateOptions, StateTarget};
#[cfg(feature = "graph")]
use acacia_animation3d::inspection::AnimationEntryTarget;
use acacia_asset::{FailedLoad, ImportTarget};
use acacia_core::AssetId;
use acacia_editor::host::package_routes::PackageRouteHandler;
use acacia_editor::host::route_args::string_arg;
#[cfg(feature = "graph")]
use acacia_editor::host::route_args::{f32_arg, integer_arg, optional_string_arg};
use acacia_editor::session::EditorSession;
use acacia_editor::state::{EditorPanelSnapshot, Node};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, routes::PackageRoute,
};
#[cfg(feature = "graph")]
use acacia_graph_editor::session::GraphEditing;
use serde_json::{Value, json};

use crate::project::{SkeletonBonesReadError, inspect_skeleton, read_imported_skeleton_from_project};
use crate::routes::AnimationRoute;
#[cfg(feature = "graph")]
use crate::session::{AnimationInspecting, AnimationInspectionError, AnimationInspectionSource, AnimatorPreviewing};

const SKELETON_REF_COMPONENT_KEY: &str = "acacia.animation.SkeletonRef";
const SKELETON_REF_COMPONENT_NAME: &str = "SkeletonRef";
const SKELETON_REF_FIELD: &str = "Skeleton";

const HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: "acacia-animation3d",
    dispatch,
    query,
};

fn query(
    snapshot: &EditorPanelSnapshot,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match AnimationRoute::from_operation(route.operation)? {
        AnimationRoute::SkeletonBones => Some(skeleton_bones_from_snapshot(
            snapshot,
            request,
            &ImportTarget::editor(),
            &mut |_| {},
        )),
        AnimationRoute::Inspect
        | AnimationRoute::RevealEntry
        | AnimationRoute::OpenPreview
        | AnimationRoute::StepPreview
        | AnimationRoute::PlayPreviewState
        | AnimationRoute::InterruptPreview
        | AnimationRoute::ClosePreview => None,
    }
}

fn dispatch(session: &mut EditorSession, route: PackageRoute, request: &EditorHostRequest) -> EditorHostResponse {
    let Some(route) = AnimationRoute::from_operation(route.operation) else {
        return EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!("Unknown animation operation '{}'.", route.operation),
        );
    };
    if route == AnimationRoute::SkeletonBones {
        let target = session
            .project_import_service()
            .ok()
            .map(|service| service.target().clone())
            .unwrap_or_else(ImportTarget::editor);
        let snapshot = session.snapshot();
        let mut failed_loads = Vec::new();
        let response =
            skeleton_bones_from_snapshot(&snapshot, request, &target, &mut |failed| failed_loads.push(failed));
        for failed in failed_loads {
            session.editor_state().report_failed_load(failed);
        }
        return response;
    }
    dispatch_graph_route(session, route, request)
}

#[cfg(feature = "graph")]
fn dispatch_graph_route(
    session: &mut EditorSession,
    route: AnimationRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        AnimationRoute::Inspect => answer(inspect(session)),
        AnimationRoute::RevealEntry => match reveal_arguments(request) {
            Ok((source, target)) => answer(reveal(session, &source, target)),
            Err(response) => response,
        },
        AnimationRoute::OpenPreview => match preview_graph(request) {
            Ok(graph) => answer(open_preview(session, graph)),
            Err(response) => response,
        },
        AnimationRoute::StepPreview => match f32_arg(request, None, "delta") {
            Ok(delta) => answer(session.step_animator_preview(delta).map(|()| json!({ "status": "ok" }))),
            Err(response) => response,
        },
        AnimationRoute::PlayPreviewState => match state_arguments(request) {
            Ok((target, options)) => answer(
                session
                    .drive_animator_preview(|animator| {
                        acacia_animation3d::engine::animator_play_state(animator, target, options)
                    })
                    .map(|handle| json!({ "status": "ok", "handle": handle })),
            ),
            Err(response) => response,
        },
        AnimationRoute::ClosePreview => {
            session.close_animator_preview();
            answer(Ok(json!({ "status": "ok" })))
        }
        AnimationRoute::InterruptPreview => {
            answer(session.interrupt_animator_preview().map(|()| json!({ "status": "ok" })))
        }
        AnimationRoute::SkeletonBones => unreachable!("handled before graph dispatch"),
    }
}

#[cfg(not(feature = "graph"))]
fn dispatch_graph_route(
    _session: &mut EditorSession,
    _route: AnimationRoute,
    _request: &EditorHostRequest,
) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::State,
        "Animation inspection and preview routes require acacia-graph.",
    )
}

fn skeleton_bones_from_snapshot(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
    target: &ImportTarget,
    on_failed_load: &mut dyn FnMut(FailedLoad),
) -> EditorHostResponse {
    let node_id = match string_arg(request, "node") {
        Ok(node_id) => node_id,
        Err(response) => return response,
    };
    let Some(node) = snapshot.nodes.iter().find(|node| node.id == node_id) else {
        return EditorHostResponse::error(EditorHostErrorKind::State, format!("Node '{node_id}' was not found."));
    };
    let Some(table) = skeleton_ref_table(snapshot, node) else {
        return skeleton_bones_reply(json!({
            "status": "none",
            "reason": "no_skeleton_ref",
            "bones": [],
        }));
    };
    let raw_id = table
        .get(SKELETON_REF_FIELD)
        .and_then(acacia_binary::Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    if raw_id.is_empty() {
        return skeleton_bones_reply(json!({
            "status": "none",
            "reason": "unassigned",
            "bones": [],
        }));
    }
    let id = match raw_id.parse::<AssetId>() {
        Ok(id) if id == AssetId::NIL => {
            return skeleton_bones_reply(json!({
                "status": "none",
                "reason": "unassigned",
                "bones": [],
            }));
        }
        Ok(id) => id,
        Err(error) => {
            return skeleton_bones_reply(json!({
                "status": "refused",
                "reason": "invalid_asset_id",
                "detail": format!("Invalid skeleton asset id '{raw_id}': {error}."),
                "bones": [],
            }));
        }
    };
    if snapshot.project_path.trim().is_empty() {
        return skeleton_bones_reply(json!({
            "status": "refused",
            "reason": "no_project",
            "detail": "No open project.",
            "skeleton": id.to_string(),
            "bones": [],
        }));
    }
    let skeleton =
        match read_imported_skeleton_from_project(Path::new(&snapshot.project_path), target, id, on_failed_load) {
            Ok(skeleton) => skeleton,
            Err(SkeletonBonesReadError::MissingImport(detail)) => {
                return skeleton_bones_reply(json!({
                    "status": "refused",
                    "reason": "missing_import",
                    "detail": detail,
                    "skeleton": id.to_string(),
                    "bones": [],
                }));
            }
            Err(SkeletonBonesReadError::Decode(detail)) => {
                return skeleton_bones_reply(json!({
                    "status": "refused",
                    "reason": "decode",
                    "detail": detail,
                    "skeleton": id.to_string(),
                    "bones": [],
                }));
            }
        };
    let pose = match inspect_skeleton(&skeleton) {
        Ok(pose) => pose,
        Err(detail) => {
            return skeleton_bones_reply(json!({
                "status": "refused",
                "reason": "invalid_skeleton",
                "detail": detail,
                "skeleton": id.to_string(),
                "bones": [],
            }));
        }
    };
    let bones: Vec<Value> = pose
        .bones
        .iter()
        .map(|bone| {
            let name = bone.path.last().map(String::as_str).unwrap_or_default();
            json!({
                "index": bone.index,
                "name": name,
                "parent": bone.parent,
            })
        })
        .collect();
    skeleton_bones_reply(json!({
        "status": "ok",
        "skeleton": id.to_string(),
        "bones": bones,
    }))
}

fn skeleton_ref_table<'a>(snapshot: &EditorPanelSnapshot, node: &'a Node) -> Option<&'a acacia_binary::Table> {
    if let Some(table) = node
        .components
        .get(SKELETON_REF_COMPONENT_NAME)
        .or_else(|| node.components.get(SKELETON_REF_COMPONENT_KEY))
        .and_then(acacia_binary::Value::as_table)
    {
        return Some(table);
    }
    node.components.iter().find_map(|(name, value)| {
        snapshot
            .component_descriptors
            .iter()
            .find(|descriptor| {
                descriptor.key.as_str() == SKELETON_REF_COMPONENT_KEY
                    && (descriptor.name == *name
                        || descriptor.key.as_str() == *name
                        || descriptor.id.to_string() == *name
                        || (!descriptor.display_name.is_empty() && descriptor.display_name == *name))
            })
            .and_then(|_| value.as_table())
    })
}

fn skeleton_bones_reply(value: Value) -> EditorHostResponse {
    EditorHostResponse::success(Some(EditorHostValue::from_json(value)))
}

#[cfg(feature = "graph")]
fn answer(outcome: Result<Value, AnimationInspectionError>) -> EditorHostResponse {
    let value = outcome.unwrap_or_else(|error| {
        json!({
            "status": "refused",
            "reason": reason(&error),
            "detail": error.to_string(),
        })
    });
    EditorHostResponse::success(Some(EditorHostValue::from_json(value)))
}

#[cfg(feature = "graph")]
fn inspect(session: &mut EditorSession) -> Result<Value, AnimationInspectionError> {
    let Some(source) = session.animation_inspection_source() else {
        return Ok(json!({ "status": "none" }));
    };
    let reading = session.inspect_animation(source)?;
    Ok(json!({
        "status": "ok",
        "source": source.to_string(),
        "previewing": matches!(source, AnimationInspectionSource::Preview(_)),
        "frame": reading.frame,
        "animators": reading.animators,
        "sprites": reading.sprites,
        "history": reading.history,
    }))
}

#[cfg(feature = "graph")]
fn reveal(
    session: &mut EditorSession,
    source: &str,
    target: AnimationEntryTarget,
) -> Result<Value, AnimationInspectionError> {
    let running = session
        .animation_inspection_source()
        .filter(|running| running.to_string() == source)
        .ok_or(AnimationInspectionError::StaleSession)?;
    session.navigate_animation_entry(running, target)?;
    Ok(json!({ "status": "ok" }))
}

#[cfg(feature = "graph")]
fn open_preview(session: &mut EditorSession, graph: Option<AssetId>) -> Result<Value, AnimationInspectionError> {
    let graph = graph
        .or_else(|| session.graphs().graph_snapshot().map(|graph| graph.asset_id))
        .ok_or(AnimationInspectionError::NoGraphOpen)?;
    session.open_animator_preview(graph)?;
    Ok(json!({ "status": "ok" }))
}

#[cfg(feature = "graph")]
fn reveal_arguments(request: &EditorHostRequest) -> Result<(String, AnimationEntryTarget), EditorHostResponse> {
    let source = string_arg(request, "source")?;
    let target = request
        .arguments
        .get("target")
        .ok_or_else(|| invalid(format!("Route '{}' requires a target.", request.api)))?;
    let target = serde_json::to_value(target)
        .and_then(serde_json::from_value)
        .map_err(|error| invalid(format!("Route '{}' cannot read its target: {error}.", request.api)))?;
    Ok((source, target))
}

#[cfg(feature = "graph")]
fn preview_graph(request: &EditorHostRequest) -> Result<Option<AssetId>, EditorHostResponse> {
    let Some(graph) = optional_string_arg(request, "graph") else {
        return Ok(None);
    };
    graph.parse().map(Some).map_err(|error| {
        invalid(format!(
            "Route '{}' cannot read asset id '{graph}': {error}.",
            request.api
        ))
    })
}

#[cfg(feature = "graph")]
fn state_arguments(request: &EditorHostRequest) -> Result<(StateTarget, PlayStateOptions), EditorHostResponse> {
    let target = StateTarget {
        channel: integer_arg(request, "channel")?,
        state: integer_arg(request, "state")?,
    };
    let fade = match request.arguments.get("fade") {
        Some(_) => f32_arg(request, None, "fade")?,
        None => 0.0,
    };
    Ok((
        target,
        PlayStateOptions {
            fade,
            ..PlayStateOptions::default()
        },
    ))
}

#[cfg(feature = "graph")]
fn reason(error: &AnimationInspectionError) -> &'static str {
    match error {
        AnimationInspectionError::StaleSession => "stale_session",
        AnimationInspectionError::StaleGraph { .. } => "stale_graph",
        AnimationInspectionError::NodeNotAuthored { .. } => "node_not_authored",
        AnimationInspectionError::Unavailable(_) => "unavailable",
        AnimationInspectionError::Decode { .. } => "decode",
        AnimationInspectionError::Graph(_) => "graph",
        AnimationInspectionError::Selection(_) => "selection",
        AnimationInspectionError::NoPreview => "no_preview",
        AnimationInspectionError::NoGraphOpen => "no_graph_open",
        AnimationInspectionError::PlayRunning => "play_running",
        AnimationInspectionError::RunsInPlay { .. } => "runs_in_play",
        AnimationInspectionError::Preview(_) => "preview",
    }
}

#[cfg(feature = "graph")]
fn invalid(message: String) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message)
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
}
