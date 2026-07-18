use super::*;

#[test]
fn service_create_edit_save_and_reopen_round_trip() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let root_id = service.snapshot().nodes[0].id.clone();

    service.select_node(&root_id);
    let result = service.rename_selected_node("Player");
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    assert!(service.snapshot().is_world_dirty);

    let result = service.save_world();
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(!service.snapshot().is_world_dirty);

    let (reopened, _) = EditorService::open_project(&project_dir).unwrap();
    assert_eq!(reopened.snapshot().nodes[0].name, "Player");
}

#[test]
fn service_reports_failed_asset_registration() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();

    let result = service.register_asset("../outside.asset");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Asset));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    assert!(service.snapshot().console_entries.iter().any(|entry| {
        entry.source == "assets" && entry.message.starts_with("Asset register failed:")
    }));
}

#[test]
fn service_reports_noop_for_empty_inspector_flush() {
    let mut service = EditorService::new();

    let result = service.flush_selected_node_inspector("", "", "", "");

    assert_eq!(result.status, EditorCommandStatus::NoOp);
    assert!(!result.is_success());
}

#[test]
fn service_reparents_node_and_reports_refresh_hints() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let root_id = service.snapshot().nodes[0].id.clone();
    service.create_node();
    let first_child = service.snapshot().selected_node_id.clone();
    service.select_node(&root_id);
    service.create_node();
    let second_child = service.snapshot().selected_node_id.clone();

    let result = service.reparent_node(&second_child, Some(&first_child));

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::History));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    let child = service
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == second_child)
        .unwrap();
    assert_eq!(child.parent_id.as_deref(), Some(first_child.as_str()));
}

#[test]
fn service_reparent_to_current_parent_is_noop() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let root_id = service.snapshot().nodes[0].id.clone();
    service.select_node(&root_id);
    service.create_node();
    let child_id = service.snapshot().selected_node_id.clone();

    let result = service.reparent_node(&child_id, Some(&root_id));

    assert_eq!(result.status, EditorCommandStatus::NoOp);
    assert!(!result.is_success());
}

#[test]
fn service_reparent_under_self_reports_validation_failure() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    service.create_node();
    let child_id = service.snapshot().selected_node_id.clone();

    let result = service.reparent_node(&child_id, Some(&child_id));

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Validation));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
}
