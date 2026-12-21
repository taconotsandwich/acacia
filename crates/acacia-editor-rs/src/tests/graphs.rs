use std::{cell::RefCell, rc::Rc};

use acacia_core::AssetId;
use acacia_graph::{
    EdgeId, GraphContextAction, GraphContextTarget, GraphDocument, GraphElementId, GraphId, GraphLiveState,
    GraphNodePreviewAnswer, GraphNodePreviewPayload, GraphSessionId, NodeId, PortId, VariableId, descriptor,
};
use serde_json::{Value, json};

use crate::{
    EditorContext, GraphEditor, GraphEditorError, GraphImportState, GraphNodeCreateOption, GraphSessionHandle,
    native::HostRequest,
};

fn with_mock_host(
    calls: Rc<RefCell<Vec<(String, Value)>>>,
    responder: impl Fn(&str, &Value) -> Value + 'static,
    body: impl FnOnce(),
) {
    let context = EditorContext::scoped(
        Rc::new(move |request| match request {
            HostRequest::Editor { api, arguments } => {
                calls.borrow_mut().push((api.clone(), arguments.clone()));
                Ok(responder(&api, &arguments))
            }
            _ => panic!("unexpected host request"),
        }),
        Default::default(),
        None,
    );
    context.with(body);
}

fn sample_snapshot_json(session_id: GraphSessionId, asset_id: AssetId, document: &GraphDocument) -> Value {
    json!({
        "sessionId": session_id.to_string(),
        "assetId": asset_id.to_string(),
        "sourcePath": "assets/graphs/test.acaciadata",
        "sourceHash": "sha256:abc",
        "revision": 3,
        "document": document,
        "view": {
            "pan": [10.0, -20.0],
            "zoom": 1.25,
            "selection": [],
            "primary": null,
        },
        "diagnostics": [],
        "importState": { "status": "Imported" },
        "nodeCreateOptions": [
            { "kind": "test.node", "label": "Node", "category": "Test" }
        ],
    })
}

fn sample_outcome_json(node_id: NodeId) -> Value {
    json!({
        "transactionId": "00000000-0000-0000-0000-000000000001",
        "revision": 4,
        "created": [{ "kind": "node", "id": node_id.to_string() }],
        "affected": [{ "kind": "node", "id": node_id.to_string() }],
        "importState": { "status": "NotAttempted" },
    })
}

fn sample_view_json(node_id: NodeId) -> Value {
    json!({
        "pan": [1.5, 2.5],
        "zoom": 0.75,
        "selection": [{ "kind": "node", "id": node_id.to_string() }],
        "primary": { "kind": "node", "id": node_id.to_string() },
    })
}

#[test]
fn graph_editor_session_lifecycle_routes_and_decoding() {
    let session_a = GraphSessionId::new();
    let session_b = GraphSessionId::new();
    let asset_a = AssetId::new();
    let asset_b = AssetId::new();
    let document = GraphDocument::new(GraphId::new(), descriptor("test.domain").unwrap(), 0);
    let snap_a = sample_snapshot_json(session_a, asset_a, &document);
    let snap_b = sample_snapshot_json(session_b, asset_b, &document);
    let calls = Rc::new(RefCell::new(Vec::new()));

    with_mock_host(
        Rc::clone(&calls),
        move |route, _args| match route {
            "Acacia.Editor.Authoring.Graph.Open" => snap_a.clone(),
            "Acacia.Editor.Authoring.Graph.OpenNew" => snap_b.clone(),
            "Acacia.Editor.Authoring.Graph.CreateFromTemplate" => json!({
                "assetId": asset_b.to_string(),
                "sessionId": session_b.to_string(),
                "snapshot": snap_b,
            }),
            "Acacia.Editor.Authoring.Graph.ListSessions" => json!({
                "activeSessionId": session_a.to_string(),
                "sessions": [
                    {
                        "sessionId": session_a.to_string(),
                        "assetId": asset_a.to_string(),
                        "sourcePath": "assets/graphs/a.acaciadata",
                        "domain": "test.domain",
                        "revision": 3,
                        "active": true,
                    },
                    {
                        "sessionId": session_b.to_string(),
                        "assetId": asset_b.to_string(),
                        "sourcePath": "assets/graphs/b.acaciadata",
                        "domain": "test.domain",
                        "revision": 1,
                        "active": false,
                    }
                ],
            }),
            "Acacia.Editor.Authoring.Graph.SetActiveSession" | "Acacia.Editor.Authoring.Graph.EmbedInWindow" => {
                snap_b.clone()
            }
            _ => panic!("unexpected route: {route}"),
        },
        || {
            let opened = GraphEditor::open(asset_a).unwrap();
            assert_eq!(opened, GraphSessionHandle::new(session_a, asset_a));
            assert_eq!(opened.id(), session_a);
            assert_eq!(opened.asset_id(), asset_a);

            let opened_new = GraphEditor::open_new(asset_b).unwrap();
            assert_eq!(opened_new, GraphSessionHandle::new(session_b, asset_b));

            let created = GraphEditor::create_from_template("test.template", "MyGraph").unwrap();
            assert_eq!(created, GraphSessionHandle::new(session_b, asset_b));

            let sessions = GraphEditor::open_sessions().unwrap();
            assert_eq!(sessions.len(), 2);
            assert!(sessions[0].active);
            assert_eq!(sessions[1].domain, "test.domain");

            let active = GraphEditor::active_session().unwrap();
            assert_eq!(active, Some(GraphSessionHandle::new(session_a, asset_a)));

            let activated = GraphEditor::set_active_session(session_b).unwrap();
            assert_eq!(activated.session_id, Some(session_b));
            assert_eq!(activated.import_state, GraphImportState::Imported);
            assert_eq!(
                activated.node_create_options,
                vec![GraphNodeCreateOption {
                    kind: "test.node".to_string(),
                    label: "Node".to_string(),
                    category: "Test".to_string(),
                }]
            );

            let embedded = GraphEditor::embed_in_window(session_b, "shader.window").unwrap();
            assert_eq!(embedded.session_id, Some(session_b));
        },
    );

    let recorded = calls.borrow();
    assert_eq!(recorded[0].0, "Acacia.Editor.Authoring.Graph.Open");
    assert_eq!(recorded[0].1, json!({ "asset": asset_a.to_string() }));
    assert_eq!(recorded[1].0, "Acacia.Editor.Authoring.Graph.OpenNew");
    assert_eq!(recorded[2].0, "Acacia.Editor.Authoring.Graph.CreateFromTemplate");
    assert_eq!(recorded[2].1, json!({ "template": "test.template", "name": "MyGraph" }));
    assert_eq!(recorded[5].0, "Acacia.Editor.Authoring.Graph.SetActiveSession");
    assert_eq!(recorded[6].0, "Acacia.Editor.Authoring.Graph.EmbedInWindow");
    assert_eq!(
        recorded[6].1,
        json!({ "session": session_b.to_string(), "window": "shader.window" })
    );
}

#[test]
fn graph_session_handle_forwards_explicit_session_across_every_operation() {
    let session_id = GraphSessionId::new();
    let asset_id = AssetId::new();
    let graph_id = GraphId::new();
    let node_id = NodeId::new();
    let port_from = PortId::new();
    let port_to = PortId::new();
    let edge_id = EdgeId::new();
    let var_id = VariableId::new();
    let document = GraphDocument::new(graph_id, descriptor("test.domain").unwrap(), 0);
    let snap = sample_snapshot_json(session_id, asset_id, &document);
    let outcome = sample_outcome_json(node_id);
    let view = sample_view_json(node_id);
    let calls = Rc::new(RefCell::new(Vec::new()));

    with_mock_host(
        Rc::clone(&calls),
        move |route, _args| match route {
            "Acacia.Editor.Authoring.Graph.Reload"
            | "Acacia.Editor.Authoring.Graph.Snapshot"
            | "Acacia.Editor.Authoring.Graph.RevealNode" => snap.clone(),
            "Acacia.Editor.Authoring.Graph.Close" | "Acacia.Editor.Authoring.Graph.SetDebugTarget" => Value::Null,
            "Acacia.Editor.Authoring.Graph.Select"
            | "Acacia.Editor.Authoring.Graph.SetViewport"
            | "Acacia.Editor.Authoring.Graph.FrameSelection" => view.clone(),
            "Acacia.Editor.Authoring.Graph.CreateNode"
            | "Acacia.Editor.Authoring.Graph.MoveNode"
            | "Acacia.Editor.Authoring.Graph.ConnectPorts"
            | "Acacia.Editor.Authoring.Graph.DisconnectEdge"
            | "Acacia.Editor.Authoring.Graph.SetNodeProperty"
            | "Acacia.Editor.Authoring.Graph.AddVariable"
            | "Acacia.Editor.Authoring.Graph.RenameVariable"
            | "Acacia.Editor.Authoring.Graph.SetVariableDefault"
            | "Acacia.Editor.Authoring.Graph.RemoveVariable" => outcome.clone(),
            "Acacia.Editor.Authoring.Graph.DeleteSelection" => Value::Null,
            "Acacia.Editor.Authoring.Graph.LiveState" => json!({
                "active": true,
                "frame": 42,
                "targets": [],
                "target": null,
                "pinnedTarget": null,
                "stale": false,
                "runningRevision": 3,
                "authoredRevision": 3,
                "nodes": {},
                "edges": {},
                "diagnostic": null,
            }),
            "Acacia.Editor.Authoring.Graph.ContextActions" => serde_json::to_value(vec![GraphContextAction {
                id: "act.one".to_string(),
                label: "One".to_string(),
                category: None,
                shortcut: None,
                enabled: true,
            }])
            .unwrap(),
            "Acacia.Editor.Authoring.Graph.ExecuteContextAction" => json!({
                "edit": outcome,
                "openAsset": asset_id.to_string(),
                "revealNode": { "graph": graph_id.to_string(), "node": node_id.to_string() },
                "message": "done",
            }),
            "Acacia.Editor.Authoring.Graph.SearchEntries" => json!([]),
            "Acacia.Editor.Authoring.Graph.NodePreviews" => serde_json::to_value(vec![GraphNodePreviewAnswer {
                node: node_id,
                payload: GraphNodePreviewPayload::Unavailable,
            }])
            .unwrap(),
            _ => panic!("unexpected route: {route}"),
        },
        || {
            let handle = GraphSessionHandle::new(session_id, asset_id);
            assert_eq!(handle.reload().unwrap().revision, 3);
            assert_eq!(handle.snapshot().unwrap().asset_id, asset_id);
            assert_eq!(
                handle
                    .select(Some(GraphElementId::Node(node_id)), true)
                    .unwrap()
                    .primary,
                Some(GraphElementId::Node(node_id))
            );
            assert_eq!(handle.select(None, false).unwrap().zoom, 0.75);
            assert_eq!(handle.create_node("test.node", [12.0, 24.0]).unwrap().revision, 4);
            assert_eq!(handle.move_node(node_id, [30.0, 40.0]).unwrap().revision, 4);
            assert_eq!(handle.delete_selection().unwrap(), None);
            assert_eq!(handle.connect_ports(port_from, port_to).unwrap().revision, 4);
            assert_eq!(handle.disconnect_edge(edge_id).unwrap().revision, 4);
            assert_eq!(handle.set_node_property(node_id, "speed", "2.5").unwrap().revision, 4);
            assert_eq!(handle.set_viewport([5.0, 6.0], 1.5).unwrap().pan, [1.5, 2.5]);
            assert_eq!(handle.frame_selection().unwrap().zoom, 0.75);
            assert_eq!(handle.reveal_node(graph_id, node_id).unwrap().revision, 3);
            assert_eq!(
                handle
                    .add_variable("test.float", Some("Speed"), Some("1.0"))
                    .unwrap()
                    .revision,
                4
            );
            assert_eq!(handle.rename_variable(var_id, "Vel").unwrap().revision, 4);
            assert_eq!(
                handle
                    .set_variable_default(var_id, Some("2.0"), Some(0))
                    .unwrap()
                    .revision,
                4
            );
            assert_eq!(handle.remove_variable(var_id).unwrap().revision, 4);

            let live: GraphLiveState = handle.live_state().unwrap();
            assert!(live.active);
            assert_eq!(live.frame, 42);
            assert_eq!(live.running_revision, Some(3));
            assert_eq!(live.authored_revision, Some(3));

            handle.set_debug_target(Some("entity-1")).unwrap();
            let target = GraphContextTarget::Node(node_id);
            let actions = handle.context_actions(&target).unwrap();
            assert_eq!(actions.len(), 1);
            assert_eq!(actions[0].id, "act.one");

            let exec = handle.execute_context_action("act.one", &target).unwrap();
            assert_eq!(exec.open_asset, Some(asset_id));
            assert_eq!(exec.reveal_node, Some((graph_id, node_id)));
            assert_eq!(exec.message.as_deref(), Some("done"));
            assert!(exec.edit.is_some());

            assert!(handle.search_entries("node").unwrap().is_empty());
            let previews = handle.node_previews(Some(&[node_id])).unwrap();
            assert_eq!(previews.len(), 1);
            assert_eq!(previews[0].node, node_id);
            handle.close().unwrap();
        },
    );

    let session_text = session_id.to_string();
    for (route, args) in calls.borrow().iter() {
        if route != "Acacia.Editor.Authoring.Graph.RevealNode" {
            assert_eq!(
                args.get("session").and_then(Value::as_str),
                Some(session_text.as_str()),
                "route {route} did not forward explicit session id"
            );
        }
    }
}

#[test]
fn graph_editor_reports_typed_errors_outside_context_and_for_bad_responses() {
    let error = GraphEditor::open_sessions().unwrap_err();
    assert!(matches!(error, GraphEditorError::EditorContext(_)));

    let calls = Rc::new(RefCell::new(Vec::new()));
    with_mock_host(
        calls,
        |_route, _args| json!({ "sessions": "not-an-array" }),
        || {
            let error = GraphEditor::open_sessions().unwrap_err();
            assert!(matches!(error, GraphEditorError::UnexpectedValue { field: "sessions" }));
        },
    );
}
