use acacia_editor::host::{command_response, object};
use acacia_editor::session::EditorCommandResult;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};
use acacia_graph::{GraphContextTarget, GraphElementId, NodeId};

use crate::GraphSessionId;
use crate::graph_authoring::{
    GraphContextActionExecution, GraphEditOutcome, GraphEditorSnapshot, GraphImportState, GraphNodeCreateOption,
    GraphSessionSummary, GraphViewState,
};
use crate::live::{GraphEdgeLiveState, GraphLiveState, GraphLiveTarget, GraphNodeLiveState};

pub(super) fn graph_snapshot_value(
    session_id: Option<GraphSessionId>,
    snapshot: GraphEditorSnapshot,
    create_options: Vec<GraphNodeCreateOption>,
) -> Result<EditorHostValue, EditorHostResponse> {
    let document = serde_json::to_value(&snapshot.document)
        .map(EditorHostValue::from_json)
        .map_err(|error| {
            EditorHostResponse::error(
                EditorHostErrorKind::HostFailure,
                format!("Failed to encode Graph document snapshot: {error}"),
            )
        })?;
    let diagnostics = serde_json::to_value(&snapshot.diagnostics)
        .map(EditorHostValue::from_json)
        .map_err(|error| {
            EditorHostResponse::error(
                EditorHostErrorKind::HostFailure,
                format!("Failed to encode Graph diagnostics: {error}"),
            )
        })?;
    Ok(object([
        (
            "sessionId",
            session_id
                .map(|id| EditorHostValue::String(id.to_string()))
                .unwrap_or(EditorHostValue::Null),
        ),
        ("assetId", snapshot.asset_id.to_string().into()),
        ("sourcePath", snapshot.source_path.display().to_string().into()),
        ("sourceHash", snapshot.source_hash.to_string().into()),
        ("revision", snapshot.revision.into()),
        ("document", document),
        ("view", graph_view_value(&snapshot.view)),
        ("diagnostics", diagnostics),
        ("importState", graph_import_state_value(&snapshot.import_state)),
        (
            "nodeCreateOptions",
            EditorHostValue::List(create_options.into_iter().map(graph_node_create_option_value).collect()),
        ),
    ]))
}

pub(super) fn graph_session_summary_value(summary: GraphSessionSummary) -> EditorHostValue {
    object([
        ("sessionId", summary.session_id.to_string().into()),
        ("assetId", summary.asset_id.to_string().into()),
        ("sourcePath", summary.source_path.display().to_string().into()),
        ("domain", summary.domain.into()),
        ("revision", summary.revision.into()),
        ("active", EditorHostValue::Bool(summary.active)),
    ])
}

pub(super) fn graph_action_execution_value(execution: GraphContextActionExecution) -> EditorHostValue {
    object([
        (
            "edit",
            execution
                .edit
                .map(graph_edit_outcome_value)
                .unwrap_or(EditorHostValue::Null),
        ),
        (
            "openAsset",
            execution
                .open_asset
                .map(|id| EditorHostValue::String(id.to_string()))
                .unwrap_or(EditorHostValue::Null),
        ),
        (
            "revealNode",
            execution
                .reveal_node
                .map(|(graph_id, node_id)| {
                    object([
                        ("graph", graph_id.to_string().into()),
                        ("node", node_id.to_string().into()),
                    ])
                })
                .unwrap_or(EditorHostValue::Null),
        ),
        (
            "message",
            execution
                .message
                .map(EditorHostValue::String)
                .unwrap_or(EditorHostValue::Null),
        ),
    ])
}

pub(super) fn graph_view_value(view: &GraphViewState) -> EditorHostValue {
    object([
        (
            "pan",
            EditorHostValue::List(
                view.pan
                    .into_iter()
                    .map(|value| EditorHostValue::F64(f64::from(value)))
                    .collect(),
            ),
        ),
        ("zoom", EditorHostValue::F64(f64::from(view.zoom))),
        (
            "selection",
            EditorHostValue::List(view.selection.iter().copied().map(graph_element_value).collect()),
        ),
        (
            "primary",
            view.primary.map(graph_element_value).unwrap_or(EditorHostValue::Null),
        ),
    ])
}

pub(super) fn graph_edit_response(
    result: EditorCommandResult,
    outcome: Option<GraphEditOutcome>,
) -> EditorHostResponse {
    command_response(result, outcome.map(graph_edit_outcome_value))
}

pub(super) fn graph_edit_outcome_value(outcome: GraphEditOutcome) -> EditorHostValue {
    object([
        ("transactionId", outcome.transaction_id.to_string().into()),
        ("revision", outcome.revision.into()),
        (
            "created",
            EditorHostValue::List(outcome.created.into_iter().map(graph_element_value).collect()),
        ),
        (
            "affected",
            EditorHostValue::List(outcome.affected.into_iter().map(graph_element_value).collect()),
        ),
        ("importState", graph_import_state_value(&outcome.import_state)),
    ])
}

fn graph_element_value(element: GraphElementId) -> EditorHostValue {
    let kind = match element {
        GraphElementId::Node(_) => "node",
        GraphElementId::Port(_) => "port",
        GraphElementId::Edge(_) => "edge",
        GraphElementId::Variable(_) => "variable",
        GraphElementId::Group(_) => "group",
        GraphElementId::Note(_) => "note",
    };
    object([("kind", kind.into()), ("id", element.value().to_string().into())])
}

fn graph_import_state_value(state: &GraphImportState) -> EditorHostValue {
    let (status, message) = match state {
        GraphImportState::NotAttempted => ("NotAttempted", EditorHostValue::Null),
        GraphImportState::Imported => ("Imported", EditorHostValue::Null),
        GraphImportState::Failed(message) => ("Failed", message.clone().into()),
    };
    object([("status", status.into()), ("message", message)])
}

fn graph_node_create_option_value(option: GraphNodeCreateOption) -> EditorHostValue {
    object([
        ("kind", option.kind.into()),
        ("label", option.label.into()),
        ("category", option.category.into()),
    ])
}

pub(super) fn graph_live_state_value(state: GraphLiveState) -> EditorHostValue {
    let nodes = state
        .nodes
        .into_iter()
        .map(|(id, node)| (id.to_string(), graph_node_live_state_value(node)))
        .collect();
    let edges = state
        .edges
        .into_iter()
        .map(|(id, edge)| (id.to_string(), graph_edge_live_state_value(edge)))
        .collect();
    object([
        ("active", EditorHostValue::Bool(state.active)),
        ("frame", EditorHostValue::U64(state.frame)),
        (
            "targets",
            EditorHostValue::List(state.targets.into_iter().map(graph_live_target_value).collect()),
        ),
        (
            "target",
            state
                .target
                .map(|id| EditorHostValue::String(id.to_string()))
                .unwrap_or(EditorHostValue::Null),
        ),
        (
            "pinnedTarget",
            state
                .pinned_target
                .map(|id| EditorHostValue::String(id.to_string()))
                .unwrap_or(EditorHostValue::Null),
        ),
        ("stale", EditorHostValue::Bool(state.stale)),
        (
            "runningRevision",
            state
                .running_revision
                .map(EditorHostValue::U64)
                .unwrap_or(EditorHostValue::Null),
        ),
        (
            "authoredRevision",
            state
                .authored_revision
                .map(EditorHostValue::U64)
                .unwrap_or(EditorHostValue::Null),
        ),
        ("nodes", EditorHostValue::Object(nodes)),
        ("edges", EditorHostValue::Object(edges)),
        (
            "diagnostic",
            state
                .diagnostic
                .map(EditorHostValue::String)
                .unwrap_or(EditorHostValue::Null),
        ),
    ])
}

fn graph_live_target_value(target: GraphLiveTarget) -> EditorHostValue {
    object([
        ("entity", target.entity.to_string().into()),
        ("label", target.label.into()),
    ])
}

fn graph_node_live_state_value(node: GraphNodeLiveState) -> EditorHostValue {
    object([
        ("status", node.status.as_str().into()),
        ("progress", finite_progress_value(node.progress)),
        (
            "value",
            node.value.map(EditorHostValue::String).unwrap_or(EditorHostValue::Null),
        ),
        (
            "diagnostic",
            node.diagnostic
                .map(EditorHostValue::String)
                .unwrap_or(EditorHostValue::Null),
        ),
    ])
}

fn graph_edge_live_state_value(edge: GraphEdgeLiveState) -> EditorHostValue {
    object([
        ("active", EditorHostValue::Bool(edge.active)),
        ("progress", finite_progress_value(edge.progress)),
    ])
}

fn finite_progress_value(progress: Option<f32>) -> EditorHostValue {
    progress
        .filter(|value| value.is_finite())
        .map(|value| EditorHostValue::F64(f64::from(value.clamp(0.0, 1.0))))
        .unwrap_or(EditorHostValue::Null)
}

pub(super) fn nullable_string_arg(
    request: &EditorHostRequest,
    name: &str,
) -> Result<Option<String>, EditorHostResponse> {
    match request.arguments.get(name) {
        None | Some(EditorHostValue::Null) => Ok(None),
        Some(EditorHostValue::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires argument '{name}' to be a string or null.",
                request.api
            ),
        )),
    }
}

pub(super) fn optional_session_arg(request: &EditorHostRequest) -> Result<Option<GraphSessionId>, EditorHostResponse> {
    match nullable_string_arg(request, "session")? {
        None => Ok(None),
        Some(raw) => raw.parse::<GraphSessionId>().map(Some).map_err(|error| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Route '{}' received invalid session UUID '{raw}': {error}", request.api),
            )
        }),
    }
}

pub(super) fn required_session_arg(request: &EditorHostRequest) -> Result<GraphSessionId, EditorHostResponse> {
    match request.arguments.get("session") {
        Some(EditorHostValue::String(raw)) => raw.parse::<GraphSessionId>().map_err(|error| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Route '{}' received invalid session UUID '{raw}': {error}", request.api),
            )
        }),
        _ => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires string argument 'session'.", request.api),
        )),
    }
}

pub(super) fn optional_bool_arg(
    request: &EditorHostRequest,
    name: &str,
    default: bool,
) -> Result<bool, EditorHostResponse> {
    match request.arguments.get(name) {
        None => Ok(default),
        Some(EditorHostValue::Bool(value)) => Ok(*value),
        Some(_) => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires argument '{name}' to be a boolean.", request.api),
        )),
    }
}

pub(super) fn optional_usize_arg(request: &EditorHostRequest, name: &str) -> Result<Option<usize>, EditorHostResponse> {
    match request.arguments.get(name) {
        None | Some(EditorHostValue::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|number| usize::try_from(number).ok())
            .map(Some)
            .ok_or_else(|| {
                EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!(
                        "Route '{}' requires argument '{name}' to be a non-negative integer or null.",
                        request.api
                    ),
                )
            }),
    }
}

pub(super) fn context_target_arg(request: &EditorHostRequest) -> Result<GraphContextTarget, EditorHostResponse> {
    let Some(raw) = request.arguments.get("target") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires object argument 'target'.", request.api),
        ));
    };
    let json = serde_json::to_value(raw).map_err(|error| {
        EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' received invalid 'target': {error}", request.api),
        )
    })?;
    serde_json::from_value(json).map_err(|error| {
        EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' received invalid GraphContextTarget: {error}", request.api),
        )
    })
}

pub(super) fn optional_node_id_list_arg(
    request: &EditorHostRequest,
    name: &str,
) -> Result<Option<Vec<NodeId>>, EditorHostResponse> {
    match request.arguments.get(name) {
        None | Some(EditorHostValue::Null) => Ok(None),
        Some(EditorHostValue::List(items)) => items
            .iter()
            .map(|item| {
                let raw = item.as_str().ok_or_else(|| {
                    EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        format!(
                            "Route '{}' requires argument '{name}' to be a list of node UUID strings.",
                            request.api
                        ),
                    )
                })?;
                raw.parse::<NodeId>().map_err(|error| {
                    EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        format!("Route '{}' received invalid node UUID '{raw}': {error}", request.api),
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        Some(_) => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires argument '{name}' to be a list of node UUID strings or null.",
                request.api
            ),
        )),
    }
}
