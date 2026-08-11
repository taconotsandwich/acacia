use crate::graph_authoring::GraphAuthoringError;
use crate::routes::GraphRoute;
use crate::session::GraphEditing;
use crate::snapshot::GraphSnapshot;
use acacia_editor::host::package_routes::{LiveRouteServices, PackageLiveRouteHandler, PackageRouteHandler};
use acacia_editor::state::EditorPanelSnapshot;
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
use acacia_graph::GraphSessionId;

mod encoding;
use encoding::{
    context_target_arg, graph_action_execution_value, graph_edit_response, graph_live_state_value,
    graph_session_summary_value, graph_snapshot_value, graph_view_value, nullable_string_arg, optional_bool_arg,
    optional_node_id_list_arg, optional_session_arg, optional_usize_arg, required_session_arg,
};

const HANDLER: PackageRouteHandler = PackageRouteHandler {
    package: "acacia-graph",
    dispatch,
    query,
};

const LIVE_HANDLER: PackageLiveRouteHandler = PackageLiveRouteHandler {
    package: "acacia-graph",
    dispatch: dispatch_live,
};

fn dispatch_live(
    services: &dyn LiveRouteServices,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match GraphRoute::from_operation(route.operation)? {
        GraphRoute::NodePreviews => graph_node_previews_live_route(services, request),
        _ => None,
    }
}

fn graph_node_previews_live_route(
    services: &dyn LiveRouteServices,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    let session_arg = match optional_session_arg(request) {
        Ok(session_arg) => session_arg,
        Err(response) => return Some(response),
    };
    let nodes = match optional_node_id_list_arg(request, "nodes") {
        Ok(nodes) => nodes,
        Err(response) => return Some(response),
    };
    let mut planned = None;
    if !services.with_session_mut(&mut |session| {
        let session_id = match session.graphs().resolve_session_id(session_arg) {
            Ok(session_id) => session_id,
            Err(error) => {
                planned = Some(Err(graph_authoring_error_response(error)));
                return;
            }
        };
        planned = Some(
            session
                .graphs()
                .plan_node_previews(session_id, nodes.as_deref())
                .map_err(graph_authoring_error_response),
        );
    }) {
        return None;
    }
    let plan = match planned? {
        Ok(plan) => plan,
        Err(response) => return Some(response),
    };
    let mut results = Some(plan.evaluate());
    let mut answers = Vec::new();
    services.with_session_mut(&mut |session| {
        let Some(results) = results.take() else {
            return;
        };
        let (evaluated, logged_error, failed_changed) =
            session.graphs_mut().record_node_preview_results(&plan, results);
        if logged_error || failed_changed {
            session.publish_snapshot();
        }
        answers = evaluated;
    });
    Some(match serde_json::to_value(answers) {
        Ok(encoded) => EditorHostResponse::success(Some(EditorHostValue::from_json(encoded))),
        Err(error) => EditorHostResponse::error(
            EditorHostErrorKind::HostFailure,
            format!("Failed to encode Graph node previews: {error}"),
        ),
    })
}

fn query(
    snapshot: &EditorPanelSnapshot,
    route: PackageRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match GraphRoute::from_operation(route.operation)? {
        GraphRoute::Snapshot => Some(graph_snapshot(snapshot, request)),
        _ => None,
    }
}

fn dispatch(session: &mut EditorSession, route: PackageRoute, request: &EditorHostRequest) -> EditorHostResponse {
    let Some(route) = GraphRoute::from_operation(route.operation) else {
        return EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!("Unknown graph operation '{}'.", route.operation),
        );
    };
    match route {
        GraphRoute::CreateShaderGraphMaterial => session.create_shader_graph_material_route(request),
        GraphRoute::CreateFromTemplate => session.graph_create_from_template_route(request),
        GraphRoute::Open => session.graph_open_route(request),
        GraphRoute::OpenNew => session.graph_open_new_route(request),
        GraphRoute::ListSessions => session.graph_list_sessions_route(),
        GraphRoute::SetActiveSession => session.graph_set_active_session_route(request),
        GraphRoute::EmbedInWindow => session.graph_embed_in_window_route(request),
        GraphRoute::Reload => session.graph_reload_route(request),
        GraphRoute::Close => session.graph_close_route(request),
        GraphRoute::Snapshot => session.graph_snapshot_route(request),
        GraphRoute::Select => session.graph_select_route(request),
        GraphRoute::CreateNode => session.graph_create_node_route(request),
        GraphRoute::MoveNode => session.graph_move_node_route(request),
        GraphRoute::DeleteSelection => session.graph_delete_selection_route(request),
        GraphRoute::ConnectPorts => session.graph_connect_ports_route(request),
        GraphRoute::DisconnectEdge => session.graph_disconnect_edge_route(request),
        GraphRoute::SetNodeProperty => session.graph_set_node_property_route(request),
        GraphRoute::SetViewport => session.graph_set_viewport_route(request),
        GraphRoute::FindDocument => session.graph_find_document_route(request),
        GraphRoute::RevealNode => session.graph_reveal_node_route(request),
        GraphRoute::FrameSelection => session.graph_frame_selection_route(request),
        GraphRoute::LiveState => session.graph_live_state_route(request),
        GraphRoute::SetDebugTarget => session.graph_set_debug_target_route(request),
        GraphRoute::AddVariable => session.graph_add_variable_route(request),
        GraphRoute::RenameVariable => session.graph_rename_variable_route(request),
        GraphRoute::SetVariableDefault => session.graph_set_variable_default_route(request),
        GraphRoute::RemoveVariable => session.graph_remove_variable_route(request),
        GraphRoute::ContextActions => session.graph_context_actions_route(request),
        GraphRoute::ExecuteContextAction => session.graph_execute_context_action_route(request),
        GraphRoute::SearchEntries => session.graph_search_entries_route(request),
        GraphRoute::NodePreviews => session.graph_node_previews_route(request),
    }
}

trait GraphRoutes {
    fn create_shader_graph_material_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_create_from_template_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_open_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_open_new_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_list_sessions_route(&self) -> EditorHostResponse;
    fn graph_set_active_session_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_embed_in_window_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_find_document_route(&self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_reveal_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_reload_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_close_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_snapshot_route(&self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_select_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_create_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_move_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_delete_selection_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_connect_ports_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_disconnect_edge_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_set_node_property_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_set_viewport_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_frame_selection_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_live_state_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_set_debug_target_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_add_variable_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_rename_variable_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_set_variable_default_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_remove_variable_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_context_actions_route(&self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_execute_context_action_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_search_entries_route(&self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_node_previews_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse;
    fn graph_snapshot_command_response(
        &self,
        session_id: Option<GraphSessionId>,
        result: EditorCommandResult,
    ) -> EditorHostResponse;
    fn graph_view_command_response(
        &self,
        session_id: Option<GraphSessionId>,
        result: EditorCommandResult,
    ) -> EditorHostResponse;
    fn session_snapshot_value(
        &self,
        session_id: Option<GraphSessionId>,
    ) -> Result<Option<EditorHostValue>, EditorHostResponse>;
}

impl GraphRoutes for EditorSession {
    fn create_shader_graph_material_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let graph_asset = match string_arg(request, "graphAsset") {
            Ok(graph_asset) => graph_asset,
            Err(response) => return response,
        };
        let (result, asset_id) = self.graphs_mut().create_shader_graph_material(&name, &graph_asset);
        command_response(result, asset_id.map(EditorHostValue::String))
    }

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
        let session_id = self.graphs().active_session_id();
        let snapshot = match self.session_snapshot_value(session_id) {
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
            (
                "sessionId",
                session_id
                    .map(|id| EditorHostValue::String(id.to_string()))
                    .unwrap_or(EditorHostValue::Null),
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
        let session_id = self.graphs().active_session_id();
        self.graph_snapshot_command_response(session_id, result)
    }

    fn graph_open_new_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        let (result, session_id) = self.graphs_mut().open_graph_in_new_session(&asset);
        self.graph_snapshot_command_response(session_id, result)
    }

    fn graph_list_sessions_route(&self) -> EditorHostResponse {
        let active = self
            .graphs()
            .active_session_id()
            .map(|id| EditorHostValue::String(id.to_string()))
            .unwrap_or(EditorHostValue::Null);
        let sessions = self
            .graphs()
            .open_sessions()
            .into_iter()
            .map(graph_session_summary_value)
            .collect();
        EditorHostResponse::success(Some(object([
            ("activeSessionId", active),
            ("sessions", EditorHostValue::List(sessions)),
        ])))
    }

    fn graph_set_active_session_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let session_id = match required_session_arg(request) {
            Ok(session_id) => session_id,
            Err(response) => return response,
        };
        let result = self.graphs_mut().set_active_session(session_id);
        self.graph_snapshot_command_response(Some(session_id), result)
    }

    fn graph_embed_in_window_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let session_id = match required_session_arg(request) {
            Ok(session_id) => session_id,
            Err(response) => return response,
        };
        let window_id = match string_arg(request, "window") {
            Ok(window_id) => window_id,
            Err(response) => return response,
        };
        let result = self.graphs_mut().embed_session_in_window(session_id, &window_id);
        self.graph_snapshot_command_response(Some(session_id), result)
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
        let session_id = self.graphs().active_session_id();
        self.graph_snapshot_command_response(session_id, result)
    }

    fn graph_reload_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let result = match target {
            Some(session_id) => self.graphs_mut().reload_session(session_id),
            None => self.graphs_mut().reload_graph_asset(),
        };
        let resolved = target.or_else(|| self.graphs().active_session_id());
        self.graph_snapshot_command_response(resolved, result)
    }

    fn graph_close_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let result = match target {
            Some(session_id) => self.graphs_mut().close_session(session_id),
            None => self.graphs_mut().close_graph_asset(),
        };
        command_response(result, None)
    }

    fn graph_snapshot_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        match target {
            Some(session_id) => match self.session_snapshot_value(Some(session_id)) {
                Ok(Some(value)) => EditorHostResponse::success(Some(value)),
                Ok(None) => EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    GraphAuthoringError::UnknownSession(session_id).to_string(),
                ),
                Err(response) => response,
            },
            None => match self.session_snapshot_value(self.graphs().active_session_id()) {
                Ok(Some(value)) => EditorHostResponse::success(Some(value)),
                Ok(None) => EditorHostResponse::success(Some(EditorHostValue::Null)),
                Err(response) => response,
            },
        }
    }

    fn graph_select_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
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
        let result = match target {
            Some(session_id) => self.graphs_mut().select_graph_element_by_id_in_session(
                session_id,
                &kind,
                id.as_deref().unwrap_or_default(),
                additive,
            ),
            None => self
                .graphs_mut()
                .select_graph_element_by_id(&kind, id.as_deref().unwrap_or_default(), additive),
        };
        self.graph_view_command_response(target, result)
    }

    fn graph_create_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let kind = match string_arg(request, "kind") {
            Ok(kind) => kind,
            Err(response) => return response,
        };
        let [x, y] = match vec2_arg(request, None, "position") {
            Ok(position) => position,
            Err(response) => return response,
        };
        let (result, outcome) = match target {
            Some(session_id) => self.graphs_mut().create_graph_node_in_session(session_id, &kind, x, y),
            None => self.graphs_mut().create_graph_node(&kind, x, y),
        };
        graph_edit_response(result, outcome)
    }

    fn graph_move_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let node = match string_arg(request, "node") {
            Ok(node) => node,
            Err(response) => return response,
        };
        let [x, y] = match vec2_arg(request, None, "position") {
            Ok(position) => position,
            Err(response) => return response,
        };
        let (result, outcome) = match target {
            Some(session_id) => self.graphs_mut().move_graph_node_in_session(session_id, &node, x, y),
            None => self.graphs_mut().move_graph_node(&node, x, y),
        };
        graph_edit_response(result, outcome)
    }

    fn graph_delete_selection_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let (result, outcome) = match target {
            Some(session_id) => self.graphs_mut().delete_selected_graph_elements_in_session(session_id),
            None => self.graphs_mut().delete_selected_graph_elements(),
        };
        graph_edit_response(result, outcome)
    }

    fn graph_connect_ports_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let from = match string_arg(request, "from") {
            Ok(from) => from,
            Err(response) => return response,
        };
        let to = match string_arg(request, "to") {
            Ok(to) => to,
            Err(response) => return response,
        };
        let (result, outcome) = match target {
            Some(session_id) => self.graphs_mut().connect_graph_ports_in_session(session_id, &from, &to),
            None => self.graphs_mut().connect_graph_ports(&from, &to),
        };
        graph_edit_response(result, outcome)
    }

    fn graph_disconnect_edge_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let edge = match string_arg(request, "edge") {
            Ok(edge) => edge,
            Err(response) => return response,
        };
        let (result, outcome) = match target {
            Some(session_id) => self.graphs_mut().disconnect_graph_edge_in_session(session_id, &edge),
            None => self.graphs_mut().disconnect_graph_edge(&edge),
        };
        graph_edit_response(result, outcome)
    }

    fn graph_set_node_property_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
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
        let (result, outcome) = match target {
            Some(session_id) => self
                .graphs_mut()
                .set_graph_node_property_by_text_in_session(session_id, &node, &property, &value),
            None => self
                .graphs_mut()
                .set_graph_node_property_by_text(&node, &property, &value),
        };
        graph_edit_response(result, outcome)
    }

    fn graph_set_viewport_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let pan = match vec2_arg(request, None, "pan") {
            Ok(pan) => pan,
            Err(response) => return response,
        };
        let zoom = match f32_arg(request, None, "zoom") {
            Ok(zoom) => zoom,
            Err(response) => return response,
        };
        let result = match target {
            Some(session_id) => self.graphs_mut().set_graph_viewport_in_session(session_id, pan, zoom),
            None => self.graphs_mut().set_graph_viewport(pan, zoom),
        };
        self.graph_view_command_response(target, result)
    }

    fn graph_frame_selection_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let result = match target {
            Some(session_id) => self.graphs_mut().frame_graph_selection_in_session(session_id),
            None => self.graphs_mut().frame_graph_selection(),
        };
        self.graph_view_command_response(target, result)
    }

    fn graph_live_state_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let state = match target {
            Some(session_id) => {
                if self.graphs().snapshot_for_session(session_id).is_none() {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::State,
                        GraphAuthoringError::UnknownSession(session_id).to_string(),
                    );
                }
                self.graphs_mut().live_state_for_session(session_id)
            }
            None => self.graphs_mut().graph_live_state(),
        };
        EditorHostResponse::success(Some(graph_live_state_value(state)))
    }

    fn graph_set_debug_target_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let entity = match nullable_string_arg(request, "entity") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let result = match target {
            Some(session_id) => self
                .graphs_mut()
                .set_debug_target_for_session(session_id, entity.as_deref()),
            None => self.graphs_mut().set_graph_debug_target(entity.as_deref()),
        };
        command_response(result, None)
    }

    fn graph_add_variable_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let data_type = match string_arg(request, "dataType") {
            Ok(data_type) => data_type,
            Err(response) => return response,
        };
        let name = match nullable_string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let default_value = match nullable_string_arg(request, "defaultValue") {
            Ok(default_value) => default_value,
            Err(response) => return response,
        };
        let session_id = match self.graphs().resolve_session_id(target) {
            Ok(session_id) => session_id,
            Err(error) => return graph_authoring_error_response(error),
        };
        let (result, outcome) = self.graphs_mut().create_graph_variable_in_session(
            session_id,
            &data_type,
            name.as_deref(),
            default_value.as_deref(),
        );
        graph_edit_response(result, outcome)
    }

    fn graph_rename_variable_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let variable = match string_arg(request, "variable") {
            Ok(variable) => variable,
            Err(response) => return response,
        };
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let session_id = match self.graphs().resolve_session_id(target) {
            Ok(session_id) => session_id,
            Err(error) => return graph_authoring_error_response(error),
        };
        let (result, outcome) = self
            .graphs_mut()
            .rename_graph_variable_in_session(session_id, &variable, &name);
        graph_edit_response(result, outcome)
    }

    fn graph_set_variable_default_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let variable = match string_arg(request, "variable") {
            Ok(variable) => variable,
            Err(response) => return response,
        };
        let value = match nullable_string_arg(request, "value") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let component = match optional_usize_arg(request, "component") {
            Ok(component) => component,
            Err(response) => return response,
        };
        let session_id = match self.graphs().resolve_session_id(target) {
            Ok(session_id) => session_id,
            Err(error) => return graph_authoring_error_response(error),
        };
        let (result, outcome) =
            self.graphs_mut()
                .set_graph_variable_default_in_session(session_id, &variable, component, value.as_deref());
        graph_edit_response(result, outcome)
    }

    fn graph_remove_variable_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let target = match optional_session_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let variable = match string_arg(request, "variable") {
            Ok(variable) => variable,
            Err(response) => return response,
        };
        let session_id = match self.graphs().resolve_session_id(target) {
            Ok(session_id) => session_id,
            Err(error) => return graph_authoring_error_response(error),
        };
        let (result, outcome) = self
            .graphs_mut()
            .delete_graph_variable_in_session(session_id, &variable);
        graph_edit_response(result, outcome)
    }

    fn graph_context_actions_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        let session_arg = match optional_session_arg(request) {
            Ok(session_arg) => session_arg,
            Err(response) => return response,
        };
        let target = match context_target_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let session_id = match self.graphs().resolve_session_id(session_arg) {
            Ok(session_id) => session_id,
            Err(error) => return graph_authoring_error_response(error),
        };
        let actions = match self.graphs().context_actions_for_session(session_id, &target) {
            Ok(actions) => actions,
            Err(error) => return graph_authoring_error_response(error),
        };
        match serde_json::to_value(actions) {
            Ok(encoded) => EditorHostResponse::success(Some(EditorHostValue::from_json(encoded))),
            Err(error) => EditorHostResponse::error(
                EditorHostErrorKind::HostFailure,
                format!("Failed to encode Graph context actions: {error}"),
            ),
        }
    }

    fn graph_execute_context_action_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let session_arg = match optional_session_arg(request) {
            Ok(session_arg) => session_arg,
            Err(response) => return response,
        };
        let action = match string_arg(request, "action") {
            Ok(action) => action,
            Err(response) => return response,
        };
        let target = match context_target_arg(request) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let session_id = match self.graphs().resolve_session_id(session_arg) {
            Ok(session_id) => session_id,
            Err(error) => return graph_authoring_error_response(error),
        };
        let (result, execution) = self
            .graphs_mut()
            .execute_context_action_in_session(session_id, &action, &target);
        command_response(result, execution.map(graph_action_execution_value))
    }

    fn graph_search_entries_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        let session_arg = match optional_session_arg(request) {
            Ok(session_arg) => session_arg,
            Err(response) => return response,
        };
        let query = optional_string_arg(request, "query").unwrap_or_default();
        let session_id = match self.graphs().resolve_session_id(session_arg) {
            Ok(session_id) => session_id,
            Err(error) => return graph_authoring_error_response(error),
        };
        let entries = match self.graphs().search_entries_for_session(session_id, &query) {
            Ok(entries) => entries,
            Err(error) => return graph_authoring_error_response(error),
        };
        match serde_json::to_value(entries) {
            Ok(encoded) => EditorHostResponse::success(Some(EditorHostValue::from_json(encoded))),
            Err(error) => EditorHostResponse::error(
                EditorHostErrorKind::HostFailure,
                format!("Failed to encode Graph search entries: {error}"),
            ),
        }
    }

    fn graph_node_previews_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let session_arg = match optional_session_arg(request) {
            Ok(session_arg) => session_arg,
            Err(response) => return response,
        };
        let nodes = match optional_node_id_list_arg(request, "nodes") {
            Ok(nodes) => nodes,
            Err(response) => return response,
        };
        let session_id = match self.graphs().resolve_session_id(session_arg) {
            Ok(session_id) => session_id,
            Err(error) => return graph_authoring_error_response(error),
        };
        let (answers, logged_error, failed_changed) =
            match self.graphs_mut().evaluate_node_previews(session_id, nodes.as_deref()) {
                Ok(result) => result,
                Err(error) => return graph_authoring_error_response(error),
            };
        if logged_error || failed_changed {
            self.publish_snapshot();
        }
        match serde_json::to_value(answers) {
            Ok(encoded) => EditorHostResponse::success(Some(EditorHostValue::from_json(encoded))),
            Err(error) => EditorHostResponse::error(
                EditorHostErrorKind::HostFailure,
                format!("Failed to encode Graph node previews: {error}"),
            ),
        }
    }

    fn graph_snapshot_command_response(
        &self,
        session_id: Option<GraphSessionId>,
        result: EditorCommandResult,
    ) -> EditorHostResponse {
        if result.status == EditorCommandStatus::Failed {
            return command_response(result, None);
        }
        match self.session_snapshot_value(session_id) {
            Ok(Some(snapshot)) => command_response(result, Some(snapshot)),
            Ok(None) => EditorHostResponse::error(
                EditorHostErrorKind::HostFailure,
                "Graph command succeeded without an open editor Graph session.",
            ),
            Err(response) => response,
        }
    }

    fn graph_view_command_response(
        &self,
        session_id: Option<GraphSessionId>,
        result: EditorCommandResult,
    ) -> EditorHostResponse {
        if result.status == EditorCommandStatus::Failed {
            return command_response(result, None);
        }
        let snapshot = match session_id {
            Some(id) => self.graphs().snapshot_for_session(id),
            None => self.graphs().graph_snapshot(),
        };
        let value = snapshot.map(|snapshot| graph_view_value(&snapshot.view));
        command_response(result, value)
    }

    fn session_snapshot_value(
        &self,
        session_id: Option<GraphSessionId>,
    ) -> Result<Option<EditorHostValue>, EditorHostResponse> {
        let Some(session_id) = session_id else {
            return Ok(None);
        };
        self.graphs()
            .snapshot_for_session(session_id)
            .map(|snapshot| {
                graph_snapshot_value(
                    Some(session_id),
                    snapshot,
                    self.graphs().node_create_options_for_session(session_id),
                )
            })
            .transpose()
    }
}

fn graph_authoring_error_response(error: GraphAuthoringError) -> EditorHostResponse {
    let kind = match &error {
        GraphAuthoringError::NoOpenGraph | GraphAuthoringError::UnknownSession(_) => EditorHostErrorKind::State,
        GraphAuthoringError::InvalidAssetId(_)
        | GraphAuthoringError::InvalidElementId(_)
        | GraphAuthoringError::InvalidEdit(_) => EditorHostErrorKind::Validation,
        _ => EditorHostErrorKind::HostFailure,
    };
    EditorHostResponse::error(kind, error.to_string())
}

fn graph_snapshot(snapshot: &EditorPanelSnapshot, request: &EditorHostRequest) -> EditorHostResponse {
    let target = match optional_session_arg(request) {
        Ok(target) => target,
        Err(response) => return response,
    };
    let panel = snapshot.graph_panel();
    match target {
        Some(session_id) => {
            let Some((graph, options)) = panel.graph_sessions.get(&session_id) else {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    GraphAuthoringError::UnknownSession(session_id).to_string(),
                );
            };
            match graph_snapshot_value(Some(session_id), graph.clone(), options.clone()) {
                Ok(value) => EditorHostResponse::success(Some(value)),
                Err(response) => response,
            }
        }
        None => {
            let Some(graph) = panel.graph_editor.clone() else {
                return EditorHostResponse::success(Some(EditorHostValue::Null));
            };
            match graph_snapshot_value(panel.active_session_id, graph, panel.graph_node_create_options.clone()) {
                Ok(value) => EditorHostResponse::success(Some(value)),
                Err(response) => response,
            }
        }
    }
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HANDLER);
    registry.add(LIVE_HANDLER);
}
