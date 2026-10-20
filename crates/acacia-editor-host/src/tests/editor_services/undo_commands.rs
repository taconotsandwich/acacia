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

fn applied_rename_services() -> std::rc::Rc<crate::editor_services::EditorServices> {
    use acacia_editor::state::{EditorState, Node, NodeDimension};
    let mut state = EditorState::default();
    state.new_world("assets/worlds/record.acacia");
    state.set_nodes(vec![Node::new_with_dimension(
        "10000000-0000-4000-8000-000000000001",
        "After",
        NodeDimension::General,
    )]);
    crate::startup::tests::services_for_session(EditorSession::from_state(state))
}

fn recorded_rename(new_name: &str) -> EditorHostRequest {
    operation(
        api::UNDO_EDITOR_UNDO_RECORD,
        serde_json::json!({
            "kind": "RenameNode", "label": "External rename", "node": "10000000-0000-4000-8000-000000000001",
            "previousName": "Before", "newName": new_name
        }),
    )
}

#[test]
fn record_preserves_the_applied_edit_and_adds_its_undo_and_redo_to_a_scope() {
    let services = applied_rename_services();
    let scope = services
        .session()
        .borrow_mut()
        .begin_operation_scope("External edit");
    let before = services.session().borrow().snapshot();
    let response = dispatch(&services, recorded_rename("After"));
    assert!(response.is_success(), "record: {response:?}");
    assert_eq!(services.session().borrow().snapshot().nodes, before.nodes);
    assert!(services
        .session()
        .borrow_mut()
        .end_operation_scope(scope)
        .is_success());
    assert_eq!(
        services.session().borrow().snapshot().undo_label,
        "External edit"
    );
    assert!(dispatch(
        &services,
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_UNDO)
    )
    .is_success());
    assert_eq!(
        services.session().borrow().snapshot().nodes[0].name,
        "Before"
    );
    assert!(!services.session().borrow().snapshot().can_undo);
    assert!(dispatch(
        &services,
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_REDO)
    )
    .is_success());
    assert_eq!(
        services.session().borrow().snapshot().nodes[0].name,
        "After"
    );
    services.shutdown();
}

#[test]
fn record_requires_an_applied_edit_and_invalidates_redo_only_on_success() {
    let services = applied_rename_services();
    services.session().borrow_mut().activate_tool("move");
    assert!(dispatch(
        &services,
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_UNDO)
    )
    .is_success());
    let before = services.session().borrow().snapshot();
    assert!(before.can_redo);
    let invalid = dispatch(&services, recorded_rename("Not applied"));
    assert_eq!(
        invalid.error.unwrap().kind,
        acacia_editor_protocol::EditorHostErrorKind::Validation
    );
    let after = services.session().borrow().snapshot();
    assert_eq!(after.nodes, before.nodes);
    assert_eq!(after.undo_label, before.undo_label);
    assert_eq!(after.redo_label, before.redo_label);
    let recorded = dispatch(&services, recorded_rename("After"));
    assert!(recorded.is_success(), "{recorded:?}");
    assert!(!services.session().borrow().snapshot().can_redo);
    services.shutdown();
}

#[test]
fn record_refuses_descriptors_without_a_complete_inverse() {
    let services = applied_rename_services();
    for kind in [
        "CreateNode",
        "DeleteNode",
        "ReparentNode",
        "AttachComponent",
        "RemoveComponent",
        "ImportAsset",
        "RenameAsset",
        "Custom",
    ] {
        let response = dispatch(
            &services,
            operation(
                api::UNDO_EDITOR_UNDO_RECORD,
                serde_json::json!({
                    "kind": kind, "label": "Incomplete inverse"
                }),
            ),
        );
        assert_eq!(
            response.error.unwrap().kind,
            acacia_editor_protocol::EditorHostErrorKind::InvalidArguments
        );
        assert!(!services.session().borrow().snapshot().can_undo);
    }
    services.shutdown();
}

#[test]
fn clear_empties_both_stacks_without_reverting_the_current_edit() {
    let services = crate::startup::tests::services_for_session(EditorSession::new());
    services.session().borrow_mut().activate_tool("move");
    services.session().borrow_mut().activate_tool("rotate");
    assert!(dispatch(
        &services,
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_UNDO)
    )
    .is_success());
    let before = services.session().borrow().snapshot();
    assert!(before.can_undo && before.can_redo);
    let cleared = dispatch(
        &services,
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_CLEAR),
    );
    assert!(cleared.is_success(), "clear: {cleared:?}");
    assert!(cleared.refresh_hints.iter().any(|hint| hint == "History"));
    let after = services.session().borrow().snapshot();
    assert_eq!(after.active_tool, before.active_tool);
    assert!(!after.can_undo && !after.can_redo);
    assert!(after.undo_label.is_empty() && after.redo_label.is_empty());
    assert_eq!(
        services.session().borrow().undo_history_head(),
        (None, None)
    );
    assert!(dispatch(
        &services,
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_CLEAR)
    )
    .is_success());
    assert!(dispatch(
        &services,
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_REDO)
    )
    .is_success());
    assert_eq!(
        services.session().borrow().snapshot().active_tool,
        before.active_tool
    );
    services.shutdown();
}

#[test]
fn clear_is_refused_in_an_open_scope_and_preserves_the_collected_edits() {
    let services = crate::startup::tests::services_for_session(EditorSession::new());
    services.session().borrow_mut().activate_tool("move");
    let scope = services
        .session()
        .borrow_mut()
        .begin_operation_scope("Pending tool");
    services.session().borrow_mut().activate_tool("rotate");
    let head = services.session().borrow().undo_history_head();
    let refused = dispatch(
        &services,
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_CLEAR),
    );
    let error = refused.error.expect("clear inside a scope is refused");
    assert_eq!(
        error.kind,
        acacia_editor_protocol::EditorHostErrorKind::State
    );
    assert!(error.message.contains("Pending tool"), "{error:?}");
    assert_eq!(services.session().borrow().operation_scope_depth(), 1);
    assert_eq!(services.session().borrow().undo_history_head(), head);
    assert!(services
        .session()
        .borrow_mut()
        .end_operation_scope(scope)
        .is_success());
    assert_eq!(
        services.session().borrow().snapshot().undo_label,
        "Pending tool"
    );
    assert!(dispatch(
        &services,
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_UNDO)
    )
    .is_success());
    assert_eq!(
        services.session().borrow().snapshot().active_tool.as_str(),
        "move"
    );
    services.shutdown();
}
