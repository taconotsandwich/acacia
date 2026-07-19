use acacia_graph::GraphElementId;

use crate::{
    graph_authoring::{
        GraphEditOutcome, GraphEditorSnapshot, GraphImportState, GraphNodeCreateOption,
        GraphViewState,
    },
    host::{
        command_response, f32_arg, json_to_host_value, object, optional_string_arg, string_arg,
        vec2_arg, EditorHost, EditorHostErrorKind, EditorHostRequest, EditorHostResponse,
        EditorHostValue,
    },
    service::{EditorCommandResult, EditorCommandStatus},
};

pub(super) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        #[cfg(feature = "editor-package-acacia-render")]
        "Acacia.Editor.Authoring.Graph.CreateShaderGraph" => {
            Some(host.graph_create_shader_graph_route(request))
        }
        "Acacia.Editor.Authoring.Graph.Open" => Some(host.graph_open_route(request)),
        "Acacia.Editor.Authoring.Graph.Reload" => Some(host.graph_reload_route()),
        "Acacia.Editor.Authoring.Graph.Close" => {
            Some(command_response(host.service.close_graph_asset(), None))
        }
        "Acacia.Editor.Authoring.Graph.Snapshot" => Some(host.graph_snapshot_route()),
        "Acacia.Editor.Authoring.Graph.Select" => Some(host.graph_select_route(request)),
        "Acacia.Editor.Authoring.Graph.CreateNode" => Some(host.graph_create_node_route(request)),
        "Acacia.Editor.Authoring.Graph.MoveNode" => Some(host.graph_move_node_route(request)),
        "Acacia.Editor.Authoring.Graph.DeleteSelection" => {
            let (result, outcome) = host.service.delete_selected_graph_elements();
            Some(graph_edit_response(result, outcome))
        }
        "Acacia.Editor.Authoring.Graph.ConnectPorts" => {
            Some(host.graph_connect_ports_route(request))
        }
        "Acacia.Editor.Authoring.Graph.DisconnectEdge" => {
            Some(host.graph_disconnect_edge_route(request))
        }
        "Acacia.Editor.Authoring.Graph.SetNodeProperty" => {
            Some(host.graph_set_node_property_route(request))
        }
        "Acacia.Editor.Authoring.Graph.SetViewport" => Some(host.graph_set_viewport_route(request)),
        "Acacia.Editor.Authoring.Graph.FrameSelection" => {
            let result = host.service.frame_graph_selection();
            Some(host.graph_view_command_response(result))
        }
        _ => None,
    }
}

impl EditorHost {
    #[cfg(feature = "editor-package-acacia-render")]
    fn graph_create_shader_graph_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let (result, asset_id) = self.service.create_shader_graph(&name);
        if result.status == EditorCommandStatus::Failed {
            return command_response(result, None);
        }
        let snapshot = match self.current_graph_snapshot_value() {
            Ok(Some(snapshot)) => snapshot,
            Ok(None) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::HostFailure,
                    "Shader Graph creation succeeded without opening an editor Graph session.",
                )
            }
            Err(response) => return response,
        };
        let value = object([
            (
                "assetId",
                asset_id
                    .map(EditorHostValue::String)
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
        let result = self.service.open_graph_asset(&asset);
        self.graph_snapshot_command_response(result)
    }

    fn graph_reload_route(&mut self) -> EditorHostResponse {
        let result = self.service.reload_graph_asset();
        self.graph_snapshot_command_response(result)
    }

    fn graph_snapshot_route(&self) -> EditorHostResponse {
        match self.current_graph_snapshot_value() {
            Ok(Some(snapshot)) => EditorHostResponse::success(Some(snapshot)),
            Ok(None) => EditorHostResponse::success(Some(EditorHostValue::Null)),
            Err(response) => response,
        }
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
        let result = self.service.select_graph_element_by_id(
            &kind,
            id.as_deref().unwrap_or_default(),
            additive,
        );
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
        let (result, outcome) = self.service.create_graph_node(&kind, x, y);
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
        let (result, outcome) = self.service.move_graph_node(&node, x, y);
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
        let (result, outcome) = self.service.connect_graph_ports(&from, &to);
        graph_edit_response(result, outcome)
    }

    fn graph_disconnect_edge_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let edge = match string_arg(request, "edge") {
            Ok(edge) => edge,
            Err(response) => return response,
        };
        let (result, outcome) = self.service.disconnect_graph_edge(&edge);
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
            .service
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
        let result = self.service.set_graph_viewport(pan, zoom);
        self.graph_view_command_response(result)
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
            .service
            .graph_snapshot()
            .map(|snapshot| graph_view_value(&snapshot.view));
        command_response(result, value)
    }

    fn current_graph_snapshot_value(&self) -> Result<Option<EditorHostValue>, EditorHostResponse> {
        self.service
            .graph_snapshot()
            .map(|snapshot| {
                graph_snapshot_value(snapshot, self.service.graph_node_create_options())
            })
            .transpose()
    }
}

fn graph_snapshot_value(
    snapshot: GraphEditorSnapshot,
    create_options: Vec<GraphNodeCreateOption>,
) -> Result<EditorHostValue, EditorHostResponse> {
    let document = serde_json::to_value(&snapshot.document)
        .map(json_to_host_value)
        .map_err(|error| {
            EditorHostResponse::error(
                EditorHostErrorKind::HostFailure,
                format!("Failed to encode Graph document snapshot: {error}"),
            )
        })?;
    let diagnostics = serde_json::to_value(&snapshot.diagnostics)
        .map(json_to_host_value)
        .map_err(|error| {
            EditorHostResponse::error(
                EditorHostErrorKind::HostFailure,
                format!("Failed to encode Graph diagnostics: {error}"),
            )
        })?;
    Ok(object([
        ("assetId", snapshot.asset_id.to_string().into()),
        (
            "sourcePath",
            snapshot.source_path.display().to_string().into(),
        ),
        ("sourceHash", snapshot.source_hash.into()),
        ("revision", snapshot.revision.into()),
        ("document", document),
        ("view", graph_view_value(&snapshot.view)),
        ("diagnostics", diagnostics),
        (
            "importState",
            graph_import_state_value(&snapshot.import_state),
        ),
        (
            "nodeCreateOptions",
            EditorHostValue::List(
                create_options
                    .into_iter()
                    .map(graph_node_create_option_value)
                    .collect(),
            ),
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
            EditorHostValue::List(
                view.selection
                    .iter()
                    .copied()
                    .map(graph_element_value)
                    .collect(),
            ),
        ),
        (
            "primary",
            view.primary
                .map(graph_element_value)
                .unwrap_or(EditorHostValue::Null),
        ),
    ])
}

fn graph_edit_response(
    result: EditorCommandResult,
    outcome: Option<GraphEditOutcome>,
) -> EditorHostResponse {
    command_response(result, outcome.map(graph_edit_outcome_value))
}

fn graph_edit_outcome_value(outcome: GraphEditOutcome) -> EditorHostValue {
    object([
        ("transactionId", outcome.transaction_id.to_string().into()),
        ("revision", outcome.revision.into()),
        (
            "created",
            EditorHostValue::List(
                outcome
                    .created
                    .into_iter()
                    .map(graph_element_value)
                    .collect(),
            ),
        ),
        (
            "affected",
            EditorHostValue::List(
                outcome
                    .affected
                    .into_iter()
                    .map(graph_element_value)
                    .collect(),
            ),
        ),
        (
            "importState",
            graph_import_state_value(&outcome.import_state),
        ),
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
    object([
        ("kind", kind.into()),
        ("id", element.uuid().to_string().into()),
    ])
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

fn nullable_string_arg(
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

fn optional_bool_arg(
    request: &EditorHostRequest,
    name: &str,
    default: bool,
) -> Result<bool, EditorHostResponse> {
    match request.arguments.get(name) {
        None => Ok(default),
        Some(EditorHostValue::Bool(value)) => Ok(*value),
        Some(_) => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires argument '{name}' to be a boolean.",
                request.api
            ),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{host::routes::descriptors, service::EditorService};

    const GRAPH_ROUTES: &[&str] = &[
        #[cfg(feature = "editor-package-acacia-render")]
        "Acacia.Editor.Authoring.Graph.CreateShaderGraph",
        "Acacia.Editor.Authoring.Graph.Open",
        "Acacia.Editor.Authoring.Graph.Reload",
        "Acacia.Editor.Authoring.Graph.Close",
        "Acacia.Editor.Authoring.Graph.Snapshot",
        "Acacia.Editor.Authoring.Graph.Select",
        "Acacia.Editor.Authoring.Graph.CreateNode",
        "Acacia.Editor.Authoring.Graph.MoveNode",
        "Acacia.Editor.Authoring.Graph.DeleteSelection",
        "Acacia.Editor.Authoring.Graph.ConnectPorts",
        "Acacia.Editor.Authoring.Graph.DisconnectEdge",
        "Acacia.Editor.Authoring.Graph.SetNodeProperty",
        "Acacia.Editor.Authoring.Graph.SetViewport",
        "Acacia.Editor.Authoring.Graph.FrameSelection",
    ];

    fn field<'a>(value: &'a EditorHostValue, name: &str) -> &'a EditorHostValue {
        let EditorHostValue::Object(fields) = value else {
            panic!("expected object, got {value:?}");
        };
        fields
            .get(name)
            .unwrap_or_else(|| panic!("missing field {name:?} in {value:?}"))
    }

    fn numbers(values: [f64; 2]) -> EditorHostValue {
        EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
    }

    #[test]
    fn graph_route_catalog_and_descriptors_are_feature_scoped_and_transactional() {
        for route in GRAPH_ROUTES {
            assert!(route.starts_with("Acacia.Editor.Authoring.Graph."));
            assert!(
                descriptors::SUPPORTED_ROUTES.contains(route),
                "missing Graph route from catalog: {route}"
            );
            let descriptor = descriptors::route_descriptor_value(route)
                .unwrap_or_else(|| panic!("missing descriptor for {route}"));
            let request = field(&descriptor, "request");
            let EditorHostValue::List(arguments) = field(request, "arguments") else {
                panic!("descriptor arguments must be a list");
            };
            for argument in arguments {
                let name = field(argument, "name").as_str().unwrap();
                assert!(
                    !matches!(name, "source" | "sourceBytes" | "document" | "commands"),
                    "Graph host route must not expose unrestricted mutation input: {route}.{name}"
                );
            }
        }

        let ffi = include_str!("../../ffi.rs");
        assert!(!ffi.contains("Authoring.Graph"));
        assert!(!ffi.contains("graph_snapshot"));
    }

    #[test]
    fn graph_routes_report_argument_and_session_errors_with_host_kinds() {
        let mut host = EditorHost::new();

        let snapshot = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.Authoring.Graph.Snapshot",
        ));
        assert!(snapshot.is_success());
        assert_eq!(snapshot.value, Some(EditorHostValue::Null));

        let missing_asset = host.dispatch(EditorHostRequest::command(
            "Acacia.Editor.Authoring.Graph.Open",
        ));
        assert_eq!(
            missing_asset.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments
        );

        let no_session = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Authoring.Graph.CreateNode")
                .with_argument("kind", "constant-color".into())
                .with_argument("position", numbers([1.0, 2.0])),
        );
        assert_eq!(no_session.error.unwrap().kind, EditorHostErrorKind::State);

        let invalid_bool = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Authoring.Graph.Select")
                .with_argument("additive", "yes".into()),
        );
        assert_eq!(
            invalid_bool.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments
        );
    }

    #[cfg(feature = "editor-package-acacia-render")]
    #[test]
    fn graph_routes_cover_the_shader_authoring_session_without_raw_writes() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("graph-host");
        let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
        let mut host = EditorHost::with_service(service);
        let render_only = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Packages.EnginePackages.SetEnabled")
                .with_argument(
                    "enabled",
                    EditorHostValue::List(vec!["acacia-render".into()]),
                ),
        );
        assert!(render_only.is_success(), "{render_only:?}");
        let unavailable = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Authoring.Graph.CreateShaderGraph")
                .with_argument("name", "Unavailable Graph".into()),
        );
        let unavailable_error = unavailable.error.expect("Graph package gate must reject");
        assert_eq!(unavailable_error.kind, EditorHostErrorKind::Asset);
        assert!(unavailable_error
            .message
            .contains("no Graph compiler is registered"));

        let packages = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Packages.EnginePackages.SetEnabled")
                .with_argument(
                    "enabled",
                    EditorHostValue::List(vec!["acacia-graph".into(), "acacia-render".into()]),
                ),
        );
        assert!(packages.is_success(), "{packages:?}");
        let EditorHostValue::List(enabled_packages) =
            field(packages.value.as_ref().unwrap(), "enabled")
        else {
            panic!("enabled packages must be a list");
        };
        for package in ["acacia-graph", "acacia-render"] {
            assert!(enabled_packages
                .iter()
                .any(|enabled| enabled.as_str() == Some(package)));
        }

        let created = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Authoring.Graph.CreateShaderGraph")
                .with_argument("name", "Host Graph".into()),
        );
        assert!(created.is_success(), "{created:?}");
        let created_value = created.value.as_ref().expect("create result");
        let asset_id = field(created_value, "assetId")
            .as_str()
            .expect("asset id")
            .to_string();
        assert!(matches!(
            field(created_value, "snapshot"),
            EditorHostValue::Object(_)
        ));

        let initial = host.service().graph_snapshot().unwrap();
        let initial_edge = initial.document.edges[0].clone();
        let from_port = initial_edge.from.port.unwrap();
        let to_port = initial_edge.to.port.unwrap();

        let disconnected = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Authoring.Graph.DisconnectEdge")
                .with_argument("edge", initial_edge.id.to_string().into()),
        );
        assert!(disconnected.is_success(), "{disconnected:?}");
        assert!(matches!(
            disconnected
                .value
                .as_ref()
                .map(|value| field(value, "transactionId")),
            Some(EditorHostValue::String(_))
        ));

        let connected = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Authoring.Graph.ConnectPorts")
                .with_argument("from", from_port.to_string().into())
                .with_argument("to", to_port.to_string().into()),
        );
        assert!(connected.is_success(), "{connected:?}");

        let node_created = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Authoring.Graph.CreateNode")
                .with_argument("kind", "constant-color".into())
                .with_argument("position", numbers([120.0, 240.0])),
        );
        assert!(node_created.is_success(), "{node_created:?}");
        let EditorHostValue::List(created_elements) =
            field(node_created.value.as_ref().unwrap(), "created")
        else {
            panic!("created elements must be a list");
        };
        let node_id = field(&created_elements[0], "id")
            .as_str()
            .unwrap()
            .to_string();

        let moved = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Authoring.Graph.MoveNode")
                .with_argument("node", node_id.clone().into())
                .with_argument("position", numbers([300.0, 360.0])),
        );
        assert!(moved.is_success(), "{moved:?}");

        let property = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Authoring.Graph.SetNodeProperty")
                .with_argument("node", node_id.clone().into())
                .with_argument("property", "acacia.shader.property.value".into())
                .with_argument("value", "0.1, 0.2, 0.3, 1.0".into()),
        );
        assert!(property.is_success(), "{property:?}");

        let selected = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Authoring.Graph.Select")
                .with_argument("kind", "node".into())
                .with_argument("id", node_id.clone().into()),
        );
        assert!(selected.is_success(), "{selected:?}");
        let EditorHostValue::List(selection) = field(selected.value.as_ref().unwrap(), "selection")
        else {
            panic!("selection must be a list");
        };
        assert_eq!(field(&selection[0], "id").as_str(), Some(node_id.as_str()));

        let viewport = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Authoring.Graph.SetViewport")
                .with_argument("pan", numbers([40.0, -16.0]))
                .with_argument("zoom", EditorHostValue::F64(1.25)),
        );
        assert!(viewport.is_success(), "{viewport:?}");
        assert_eq!(
            field(viewport.value.as_ref().unwrap(), "zoom").as_f64(),
            Some(1.25)
        );

        let framed = host.dispatch(EditorHostRequest::command(
            "Acacia.Editor.Authoring.Graph.FrameSelection",
        ));
        assert!(framed.is_success(), "{framed:?}");

        let deleted = host.dispatch(EditorHostRequest::command(
            "Acacia.Editor.Authoring.Graph.DeleteSelection",
        ));
        assert!(deleted.is_success(), "{deleted:?}");
        assert!(host
            .service()
            .graph_snapshot()
            .unwrap()
            .document
            .nodes
            .iter()
            .all(|node| node.id.to_string() != node_id));

        let reloaded = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.Authoring.Graph.Reload",
        ));
        assert!(reloaded.is_success(), "{reloaded:?}");

        let snapshot = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.Authoring.Graph.Snapshot",
        ));
        assert!(snapshot.is_success(), "{snapshot:?}");
        let snapshot_json = serde_json::to_string(snapshot.value.as_ref().unwrap()).unwrap();
        assert!(!snapshot_json.contains("sourceBytes"));
        assert!(!snapshot_json.contains("source_bytes"));

        let closed = host.dispatch(EditorHostRequest::command(
            "Acacia.Editor.Authoring.Graph.Close",
        ));
        assert!(closed.is_success(), "{closed:?}");
        assert_eq!(
            host.dispatch(EditorHostRequest::value(
                "Acacia.Editor.Authoring.Graph.Snapshot"
            ))
            .value,
            Some(EditorHostValue::Null)
        );

        let opened = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Authoring.Graph.Open")
                .with_argument("asset", asset_id.into()),
        );
        assert!(opened.is_success(), "{opened:?}");
    }
}
