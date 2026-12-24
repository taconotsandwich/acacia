use super::*;

#[test]
fn session_create_edit_save_and_reopen_round_trip() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let root_id = session.snapshot().nodes[0].id.clone();

    session.select_node(&root_id);
    let result = session.rename_selected_node("Player");
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    assert!(session.snapshot().is_world_dirty);

    let result = session.save_world();
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(!session.snapshot().is_world_dirty);

    let (reopened, _) = EditorSession::open_project(&project_dir, None).unwrap();
    assert_eq!(reopened.snapshot().nodes[0].name, "Player");
}

#[test]
fn session_reports_failed_asset_registration() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();

    let result = session.register_asset("../outside.asset");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Asset));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| { entry.source == "assets" && entry.message.starts_with("Asset register failed:") })
    );
}

#[test]
fn session_reports_noop_for_empty_inspector_flush() {
    let mut session = EditorSession::new();

    let result = session.flush_selected_node_inspector("", "", "", "");

    assert_eq!(result.status, EditorCommandStatus::NoOp);
    assert!(!result.is_success());
}

#[test]
fn session_reparents_node_and_reports_refresh_hints() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let root_id = session.snapshot().nodes[0].id.clone();
    session.create_node();
    let first_child = session.snapshot().selected_node_id.clone();
    session.select_node(&root_id);
    session.create_node();
    let second_child = session.snapshot().selected_node_id.clone();

    let result = session.reparent_node(&second_child, Some(&first_child));

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::History));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    let child = session
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == second_child)
        .cloned()
        .unwrap();
    assert_eq!(child.parent_id.as_deref(), Some(first_child.as_str()));
}

#[test]
fn session_reparent_to_current_parent_is_noop() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let root_id = session.snapshot().nodes[0].id.clone();
    session.select_node(&root_id);
    session.create_node();
    let child_id = session.snapshot().selected_node_id.clone();

    let result = session.reparent_node(&child_id, Some(&root_id));

    assert_eq!(result.status, EditorCommandStatus::NoOp);
    assert!(!result.is_success());
}

#[test]
fn session_reparent_under_self_reports_validation_failure() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.create_node();
    let child_id = session.snapshot().selected_node_id.clone();

    let result = session.reparent_node(&child_id, Some(&child_id));

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Validation));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
}
