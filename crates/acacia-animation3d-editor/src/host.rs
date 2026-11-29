use crate::routes::AnimationRoute;
use acacia_editor::host::package_routes::{PackageRouteHandler, no_query};
#[cfg(feature = "graph")]
use acacia_graph_editor::session::GraphEditing;

const HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: "acacia-animation3d",
    dispatch,
    query: no_query,
};

use acacia_animation3d::graph::eval::{PlayStateOptions, StateTarget};
use acacia_animation3d::inspection::AnimationEntryTarget;
use acacia_core::AssetId;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    routes::PackageRoute,
};
use serde_json::{Value, json};

use acacia_editor::host::route_args::{f32_arg, optional_string_arg, string_arg, u64_arg};
use acacia_editor::session::EditorSession;

use crate::session::{
    AnimationInspecting, AnimationInspectionError, AnimationInspectionSource, AnimatorPreviewing,
};

fn dispatch(
    session: &mut EditorSession,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let Some(route) = AnimationRoute::from_operation(route.operation) else {
        return EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!("Unknown animation operation '{}'.", route.operation),
        );
    };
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
            Ok(delta) => answer(
                session
                    .step_animator_preview(delta)
                    .map(|()| json!({ "status": "ok" })),
            ),
            Err(response) => response,
        },
        AnimationRoute::PlayPreviewState => match state_arguments(request) {
            Ok((target, options)) => answer(
                session
                    .drive_animator_preview(|animator| animator.play_state(target, options))
                    .map(|handle| json!({ "status": "ok", "handle": handle.id() })),
            ),
            Err(response) => response,
        },
        AnimationRoute::ClosePreview => {
            session.close_animator_preview();
            answer(Ok(json!({ "status": "ok" })))
        }
        AnimationRoute::InterruptPreview => answer(
            session
                .interrupt_animator_preview()
                .map(|()| json!({ "status": "ok" })),
        ),
    }
}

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

fn open_preview(
    session: &mut EditorSession,
    graph: Option<AssetId>,
) -> Result<Value, AnimationInspectionError> {
    let graph = graph
        .or_else(|| {
            session
                .graphs()
                .graph_snapshot()
                .map(|graph| graph.asset_id)
        })
        .ok_or(AnimationInspectionError::NoGraphOpen)?;
    session.open_animator_preview(graph)?;
    Ok(json!({ "status": "ok" }))
}

fn reveal_arguments(
    request: &EditorHostRequest,
) -> Result<(String, AnimationEntryTarget), EditorHostResponse> {
    let source = string_arg(request, "source")?;
    let target = request
        .arguments
        .get("target")
        .ok_or_else(|| invalid(format!("Route '{}' requires a target.", request.api)))?;
    let target = serde_json::to_value(target)
        .and_then(serde_json::from_value)
        .map_err(|error| {
            invalid(format!(
                "Route '{}' cannot read its target: {error}.",
                request.api
            ))
        })?;
    Ok((source, target))
}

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

fn state_arguments(
    request: &EditorHostRequest,
) -> Result<(StateTarget, PlayStateOptions), EditorHostResponse> {
    let index =
        |name: &str| u64_arg(request, name).map(|value| value.min(u64::from(u32::MAX)) as u32);
    let target = StateTarget {
        channel: index("channel")?,
        state: u16::try_from(index("state")?).map_err(|error| {
            invalid(format!(
                "Route '{}' cannot read its state: {error}.",
                request.api
            ))
        })?,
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

fn invalid(message: String) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message)
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
}
