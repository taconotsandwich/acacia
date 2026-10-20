use acacia_editor::{host::EditorHost, session::EditorSession};
use acacia_editor_protocol::{routes::api, EditorHostRequest, EditorHostResponse, EditorHostValue};

fn dispatch(
    services: &crate::editor_services::EditorServices,
    request: EditorHostRequest,
) -> EditorHostResponse {
    services.dispatch(
        &EditorHost::new(),
        crate::render_coordinator::tick::EditorSurfaceMetrics {
            world: None,
            asset_preview: None,
            game_view: None,
        },
        &request,
    )
}

fn operation(api: &str, value: serde_json::Value) -> EditorHostRequest {
    EditorHostRequest::new(api).with_argument("operation", EditorHostValue::from_json(value))
}

#[test]
fn execute_applies_and_records_one_step_and_joins_an_open_scope() {
    let services = crate::startup::tests::services_for_session(EditorSession::new());
    services.session().borrow_mut().new_world(None);
    let create = || {
        operation(
            api::UNDO_EDITOR_UNDO_EXECUTE,
            serde_json::json!({
                "kind": "CreateNode", "label": "Add logic",
                "options": { "name": "Logic", "dimension": "general", "parent": null }
            }),
        )
    };
    let before = services.session().borrow().snapshot().nodes.len();
    let result = dispatch(&services, create());
    assert!(result.is_success(), "execute: {result:?}");
    let snapshot = services.session().borrow().snapshot();
    assert_eq!(snapshot.nodes.len(), before + 1);
    assert_eq!(snapshot.undo_label, "Add logic");
    assert!(dispatch(
        &services,
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_UNDO)
    )
    .is_success());
    assert_eq!(services.session().borrow().snapshot().nodes.len(), before);
    assert!(dispatch(
        &services,
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_REDO)
    )
    .is_success());
    assert_eq!(
        services.session().borrow().snapshot().nodes.len(),
        before + 1
    );

    let scope = services
        .session()
        .borrow_mut()
        .begin_operation_scope("Two logic nodes");
    assert!(dispatch(&services, create()).is_success());
    assert!(dispatch(&services, create()).is_success());
    assert!(services
        .session()
        .borrow_mut()
        .end_operation_scope(scope)
        .is_success());
    assert_eq!(
        services.session().borrow().snapshot().undo_label,
        "Two logic nodes"
    );
    assert!(dispatch(
        &services,
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_UNDO)
    )
    .is_success());
    assert_eq!(
        services.session().borrow().snapshot().nodes.len(),
        before + 1
    );
    services.shutdown();
}

#[test]
fn execute_uses_the_actual_before_state_and_failed_edits_leave_history_alone() {
    let services = crate::startup::tests::services_for_session(EditorSession::new());
    services.session().borrow_mut().new_world(None);
    let before = services.session().borrow().snapshot();
    let node = before.nodes[0].id.clone();
    let rename = |name: &str| {
        operation(
            api::UNDO_EDITOR_UNDO_EXECUTE,
            serde_json::json!({
                "kind": "RenameNode", "label": "Name root", "node": node,
                "previousName": "Stale caller name", "newName": name
            }),
        )
    };
    let failed = dispatch(&services, rename("invalid/name"));
    assert!(!failed.is_success(), "{failed:?}");
    let after = services.session().borrow().snapshot();
    assert_eq!(after.nodes, before.nodes);
    assert_eq!(after.selected_node_id, before.selected_node_id);
    assert_eq!(after.undo_label, before.undo_label);
    assert_eq!(services.session().borrow().operation_scope_depth(), 0);

    let executed = dispatch(&services, rename("Renamed"));
    assert!(executed.is_success(), "{executed:?}");
    assert!(executed.refresh_hints.iter().any(|hint| hint == "History"));
    assert_eq!(
        services.session().borrow().snapshot().nodes[0].name,
        "Renamed"
    );
    assert!(dispatch(
        &services,
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_UNDO)
    )
    .is_success());
    assert_eq!(
        services.session().borrow().snapshot().nodes[0].name,
        before.nodes[0].name
    );
    assert!(dispatch(
        &services,
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_REDO)
    )
    .is_success());
    assert_eq!(
        services.session().borrow().snapshot().nodes[0].name,
        "Renamed"
    );
    services.shutdown();
}

#[test]
fn execute_refuses_operations_without_an_undo_path_before_touching_history() {
    let services = crate::startup::tests::services_for_session(EditorSession::new());
    for kind in [
        "ImportAsset",
        "ReimportAsset",
        "CreateFolder",
        "DeleteFolder",
        "Custom",
        "Unknown",
    ] {
        let response = dispatch(
            &services,
            operation(
                api::UNDO_EDITOR_UNDO_EXECUTE,
                serde_json::json!({
                    "kind": kind, "label": "Unsupported"
                }),
            ),
        );
        assert_eq!(
            response.error.unwrap().kind,
            acacia_editor_protocol::EditorHostErrorKind::InvalidArguments
        );
        assert_eq!(services.session().borrow().operation_scope_depth(), 0);
        assert!(!services.session().borrow().snapshot().can_undo);
    }
    services.shutdown();
}
