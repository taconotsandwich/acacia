use crate::routes::GraphRoute;
use crate::session::GraphEditing;
use crate::snapshot::GraphSnapshot;
use acacia_editor::host::package_routes::PackageRouteHandler;
use acacia_editor::state::EditorPanelSnapshot;

const HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: "acacia-graph",
    dispatch,
    query,
};

fn query(
    snapshot: &EditorPanelSnapshot,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match GraphRoute::from_operation(route.operation)? {
        GraphRoute::Snapshot => Some(graph_snapshot(snapshot)),
        GraphRoute::ShaderGraphCompile => Some(crate::shader_compile::shader_graph_compile(request)),
        _ => None,
    }
}

use acacia_graph::GraphElementId;

use crate::graph_authoring::{
    GraphEditOutcome, GraphEditorSnapshot, GraphImportState, GraphNodeCreateOption, GraphViewState,
};
use crate::live::{GraphEdgeLiveState, GraphLiveState, GraphLiveTarget, GraphNodeLiveState};
use acacia_editor::{
    host::{
        command_response, object,
        route_args::{f32_arg, optional_string_arg, string_arg, vec2_arg},
    },
    session::{EditorCommandResult, EditorCommandStatus, EditorSession},
};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, routes::PackageRoute,
};

fn dispatch(session: &mut EditorSession, route: PackageRoute, request: &EditorHostRequest) -> EditorHostResponse {
    let Some(route) = GraphRoute::from_operation(route.operation) else {
        return EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!("Unknown graph operation '{}'.", route.operation),
        );
    };
    match route {
        GraphRoute::ShaderGraphCompile => crate::shader_compile::shader_graph_compile(request),
        GraphRoute::CreateFromTemplate => session.graph_create_from_template_route(request),
        GraphRoute::Open => session.graph_open_route(request),
        GraphRoute::Reload => session.graph_reload_route(),
        GraphRoute::Close => command_response(session.graphs_mut().close_graph_asset(), None),
        GraphRoute::Snapshot => graph_snapshot(&session.snapshot()),
        GraphRoute::Select => session.graph_select_route(request),
        GraphRoute::CreateNode => session.graph_create_node_route(request),
        GraphRoute::MoveNode => session.graph_move_node_route(request),
        GraphRoute::DeleteSelection => {
            let (result, outcome) = session.graphs_mut().delete_selected_graph_elements();
            graph_edit_response(result, outcome)
        }
        GraphRoute::ConnectPorts => session.graph_connect_ports_route(request),
        GraphRoute::DisconnectEdge => session.graph_disconnect_edge_route(request),
        GraphRoute::SetNodeProperty => session.graph_set_node_property_route(request),
        GraphRoute::SetViewport => session.graph_set_viewport_route(request),
        GraphRoute::FindDocument => session.graph_find_document_route(request),
        GraphRoute::RevealNode => session.graph_reveal_node_route(request),
        GraphRoute::FrameSelection => {
            let result = session.graphs_mut().frame_graph_selection();
            session.graph_view_command_response(result)
        }
        GraphRoute::LiveState => session.graph_live_state_route(),
        GraphRoute::SetDebugTarget => session.graph_set_debug_target_route(request),
    }
}

trait GraphRoutes {
    fn graph_create_from_template_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;

    fn graph_open_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;

    fn graph_find_document_route(&self, request: &EditorHostRequest) -> EditorHostResponse;

    fn graph_reveal_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;

    fn graph_reload_route(&mut self) -> EditorHostResponse;

    fn graph_select_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;

    fn graph_create_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;

    fn graph_move_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;

    fn graph_connect_ports_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;

    fn graph_disconnect_edge_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;

    fn graph_set_node_property_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;

    fn graph_set_viewport_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;

    fn graph_live_state_route(&mut self) -> EditorHostResponse;

    fn graph_set_debug_target_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;

    fn graph_snapshot_command_response(&self, result: EditorCommandResult) -> EditorHostResponse;

    fn graph_view_command_response(&self, result: EditorCommandResult) -> EditorHostResponse;

    fn current_graph_snapshot_value(&self) -> Result<Option<EditorHostValue>, EditorHostResponse>;
}

impl GraphRoutes for EditorSession {
    fn graph_create_from_template_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let template = match string_arg(request, "template") {
            Ok(template) => template,
            Err(response) => return response,
        };
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let (result, asset_id) = self.graphs_mut().create_graph_from_template(&template, &name);
        if result.status == EditorCommandStatus::Failed {
            return command_response(result, None);
        }
        let snapshot = match self.current_graph_snapshot_value() {
            Ok(Some(snapshot)) => snapshot,
            Ok(None) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::HostFailure,
                    "Graph creation succeeded without opening an editor Graph session.",
                );
            }
            Err(response) => return response,
        };
        let value = object([
            (
                "assetId",
                asset_id.map(EditorHostValue::String).unwrap_or(EditorHostValue::Null),
            ),
            ("snapshot", snapshot),
        ]);
        command_response(result, Some(value))
    }

    fn graph_open_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        let result = self.graphs_mut().open_graph_asset(&asset);
        self.graph_snapshot_command_response(result)
    }

    fn graph_find_document_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        let graph = match string_arg(request, "graph") {
            Ok(graph) => graph,
            Err(response) => return response,
        };
        let found = match self.graphs().find_graph_document(&graph) {
            Ok(found) => found,
            Err(error) => {
                return EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, error.to_string());
            }
        };
        let Some((asset, document)) = found else {
            return EditorHostResponse::success(Some(EditorHostValue::Null));
        };
        match serde_json::to_value(&document) {
            Ok(document) => EditorHostResponse::success(Some(object([
                ("assetId", asset.into()),
                ("document", EditorHostValue::from_json(document)),
            ]))),
            Err(error) => EditorHostResponse::error(
                EditorHostErrorKind::HostFailure,
                format!("Failed to encode Graph document: {error}"),
            ),
        }
    }

    fn graph_reveal_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let graph = match string_arg(request, "graph") {
            Ok(graph) => graph,
            Err(response) => return response,
        };
        let node = match string_arg(request, "node") {
            Ok(node) => node,
            Err(response) => return response,
        };
        let result = self.graphs_mut().reveal_graph_node(&graph, &node);
        self.graph_snapshot_command_response(result)
    }

    fn graph_reload_route(&mut self) -> EditorHostResponse {
        let result = self.graphs_mut().reload_graph_asset();
        self.graph_snapshot_command_response(result)
    }

    fn graph_select_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match nullable_string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let kind = if id.is_some() {
            match string_arg(request, "kind") {
                Ok(kind) => kind,
                Err(response) => return response,
            }
        } else {
            optional_string_arg(request, "kind").unwrap_or_default()
        };
        let additive = match optional_bool_arg(request, "additive", false) {
            Ok(additive) => additive,
            Err(response) => return response,
        };
        let result = self
            .graphs_mut()
            .select_graph_element_by_id(&kind, id.as_deref().unwrap_or_default(), additive);
        self.graph_view_command_response(result)
    }

    fn graph_create_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let kind = match string_arg(request, "kind") {
            Ok(kind) => kind,
            Err(response) => return response,
        };
        let [x, y] = match vec2_arg(request, None, "position") {
            Ok(position) => position,
            Err(response) => return response,
        };
        let (result, outcome) = self.graphs_mut().create_graph_node(&kind, x, y);
        graph_edit_response(result, outcome)
    }

    fn graph_move_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node = match string_arg(request, "node") {
            Ok(node) => node,
            Err(response) => return response,
        };
        let [x, y] = match vec2_arg(request, None, "position") {
            Ok(position) => position,
            Err(response) => return response,
        };
        let (result, outcome) = self.graphs_mut().move_graph_node(&node, x, y);
        graph_edit_response(result, outcome)
    }

    fn graph_connect_ports_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let from = match string_arg(request, "from") {
            Ok(from) => from,
            Err(response) => return response,
        };
        let to = match string_arg(request, "to") {
            Ok(to) => to,
            Err(response) => return response,
        };
        let (result, outcome) = self.graphs_mut().connect_graph_ports(&from, &to);
        graph_edit_response(result, outcome)
    }

    fn graph_disconnect_edge_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let edge = match string_arg(request, "edge") {
            Ok(edge) => edge,
            Err(response) => return response,
        };
        let (result, outcome) = self.graphs_mut().disconnect_graph_edge(&edge);
        graph_edit_response(result, outcome)
    }

    fn graph_set_node_property_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node = match string_arg(request, "node") {
            Ok(node) => node,
            Err(response) => return response,
        };
        let property = match string_arg(request, "property") {
            Ok(property) => property,
            Err(response) => return response,
        };
        let value = match string_arg(request, "value") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let (result, outcome) = self
            .graphs_mut()
            .set_graph_node_property_by_text(&node, &property, &value);
        graph_edit_response(result, outcome)
    }

    fn graph_set_viewport_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let pan = match vec2_arg(request, None, "pan") {
            Ok(pan) => pan,
            Err(response) => return response,
        };
        let zoom = match f32_arg(request, None, "zoom") {
            Ok(zoom) => zoom,
            Err(response) => return response,
        };
        let result = self.graphs_mut().set_graph_viewport(pan, zoom);
        self.graph_view_command_response(result)
    }

    fn graph_live_state_route(&mut self) -> EditorHostResponse {
        let state = self.graphs_mut().graph_live_state();
        EditorHostResponse::success(Some(graph_live_state_value(state)))
    }

    fn graph_set_debug_target_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match nullable_string_arg(request, "entity") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let result = self.graphs_mut().set_graph_debug_target(entity.as_deref());
        command_response(result, None)
    }

    fn graph_snapshot_command_response(&self, result: EditorCommandResult) -> EditorHostResponse {
        if result.status == EditorCommandStatus::Failed {
            return command_response(result, None);
        }
        match self.current_graph_snapshot_value() {
            Ok(Some(snapshot)) => command_response(result, Some(snapshot)),
            Ok(None) => EditorHostResponse::error(
                EditorHostErrorKind::HostFailure,
                "Graph command succeeded without an open editor Graph session.",
            ),
            Err(response) => response,
        }
    }

    fn graph_view_command_response(&self, result: EditorCommandResult) -> EditorHostResponse {
        if result.status == EditorCommandStatus::Failed {
            return command_response(result, None);
        }
        let value = self
            .graphs()
            .graph_snapshot()
            .map(|snapshot| graph_view_value(&snapshot.view));
        command_response(result, value)
    }

    fn current_graph_snapshot_value(&self) -> Result<Option<EditorHostValue>, EditorHostResponse> {
        self.graphs()
            .graph_snapshot()
            .map(|snapshot| graph_snapshot_value(snapshot, self.graphs().graph_node_create_options()))
            .transpose()
    }
}

fn graph_snapshot_value(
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

fn graph_view_value(view: &GraphViewState) -> EditorHostValue {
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

fn graph_edit_response(result: EditorCommandResult, outcome: Option<GraphEditOutcome>) -> EditorHostResponse {
    command_response(result, outcome.map(graph_edit_outcome_value))
}

fn graph_edit_outcome_value(outcome: GraphEditOutcome) -> EditorHostValue {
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

fn graph_live_state_value(state: GraphLiveState) -> EditorHostValue {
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

fn nullable_string_arg(request: &EditorHostRequest, name: &str) -> Result<Option<String>, EditorHostResponse> {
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

fn optional_bool_arg(request: &EditorHostRequest, name: &str, default: bool) -> Result<bool, EditorHostResponse> {
    match request.arguments.get(name) {
        None => Ok(default),
        Some(EditorHostValue::Bool(value)) => Ok(*value),
        Some(_) => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires argument '{name}' to be a boolean.", request.api),
        )),
    }
}

fn graph_snapshot(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    let Some(graph) = snapshot.graph_panel().graph_editor.clone() else {
        return EditorHostResponse::success(Some(acacia_editor_protocol::EditorHostValue::Null));
    };
    match graph_snapshot_value(graph, snapshot.graph_panel().graph_node_create_options.clone()) {
        Ok(value) => EditorHostResponse::success(Some(value)),
        Err(response) => response,
    }
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
}
