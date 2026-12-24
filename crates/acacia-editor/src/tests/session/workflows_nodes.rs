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

/// A project with the top-level nodes A, B and C after its own. They have no
/// transform, which only a build with a rendering package keeps on a move.
fn with_three_nodes(project_dir: &std::path::Path) -> (EditorSession, [String; 3]) {
    let (mut session, _) = EditorSession::create_project(project_dir, None).unwrap();
    let nodes = ["A", "B", "C"].map(|name| {
        let (result, id) = session.create_node_with_options(
            Some(name),
            crate::state::NewNodeParent::TopLevel,
            None,
            crate::state::NodeDimension::General,
        );
        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        id.unwrap()
    });
    (session, nodes)
}

fn sibling_index(session: &EditorSession, id: &str) -> i32 {
    let nodes = session.snapshot().nodes;
    nodes.iter().find(|node| node.id == id).unwrap().order
}

#[test]
fn a_hierarchy_command_that_leaves_every_node_alone_is_a_no_op() {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, [a, b, _]) = with_three_nodes(&temp.path().join("sample-project"));
    let nodes = session.snapshot().nodes;
    let undo = session.snapshot().undo_label;
    let index = sibling_index(&session, &a);
    let every_root: Vec<String> = nodes
        .iter()
        .filter(|node| node.parent_id.is_none())
        .map(|node| node.id.clone())
        .collect();
    let every_root: Vec<&str> = every_root.iter().map(String::as_str).collect();

    let results = [
        (
            session.move_node(&a, &b, crate::state::DropPosition::Before),
            format!("Node {a} already in that position."),
        ),
        (
            session.reorder_node(&a, index),
            format!("Node {a} already has that sibling index."),
        ),
        (
            session.reparent_node(&a, None),
            format!("Node {a} already has that parent."),
        ),
        (session.delete_nodes(&[]), "No nodes deleted.".to_owned()),
        (session.delete_nodes(&every_root), "No nodes deleted.".to_owned()),
    ];

    for (result, message) in results {
        assert_eq!(result.status, EditorCommandStatus::NoOp, "{result:?}");
        assert_eq!(result.message, message);
        assert_eq!(result.refresh_hints, [EditorRefreshHint::Console]);
    }
    assert_eq!(session.snapshot().nodes, nodes);
    assert_eq!(session.snapshot().undo_label, undo);
}

#[test]
fn deleting_the_only_node_and_keeping_its_children_is_a_no_op() {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, [a, ..]) = with_three_nodes(&temp.path().join("sample-project"));
    let others: Vec<String> = session
        .snapshot()
        .nodes
        .iter()
        .map(|node| node.id.clone())
        .filter(|id| *id != a)
        .collect();
    let others: Vec<&str> = others.iter().map(String::as_str).collect();
    assert_eq!(session.delete_nodes(&others).status, EditorCommandStatus::Succeeded);

    let result = session.delete_node_keeping_children(&a);

    assert_eq!(result.status, EditorCommandStatus::NoOp);
    assert_eq!(result.message, "No nodes deleted.");
    assert_eq!(result.refresh_hints, [EditorRefreshHint::Console]);
    assert_eq!(session.snapshot().nodes.len(), 1);
}

#[test]
fn a_hierarchy_command_that_changes_a_node_reports_the_change() {
    type Command = fn(&mut EditorSession, &[String; 3]) -> EditorCommandResult;
    let commands: [(&str, Command); 5] = [
        ("Moved node", |session, [a, _, c]| {
            session.move_node(a, c, crate::state::DropPosition::After)
        }),
        ("Reordered node", |session, [_, _, c]| session.reorder_node(c, 0)),
        ("Reparented node", |session, [a, b, _]| {
            session.reparent_node(b, Some(a))
        }),
        ("Deleted node", |session, [a, ..]| {
            session.delete_node_keeping_children(a)
        }),
        ("Deleted selected nodes", |session, [_, _, c]| {
            session.delete_nodes(&[c.as_str()])
        }),
    ];
    let temp = tempfile::tempdir().unwrap();
    let (mut session, nodes) = with_three_nodes(&temp.path().join("sample-project"));
    for (message, command) in commands {
        let before = session.snapshot().nodes;

        let result = command(&mut session, &nodes);

        assert_eq!(result.status, EditorCommandStatus::Succeeded, "{result:?}");
        assert!(result.message.starts_with(message), "{result:?}");
        assert_eq!(
            result.refresh_hints,
            [
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ]
        );
        assert_ne!(session.snapshot().nodes, before, "{message}");
    }
}

#[test]
fn a_command_that_needs_one_fact_of_the_session_builds_no_snapshot() {
    type Command = fn(&mut EditorSession, &[String; 3]) -> EditorCommandResult;
    let commands: [(&str, Command); 19] = [
        ("select for context", |session, [a, ..]| {
            session.select_node_for_context(a)
        }),
        ("add to the selection", |session, [_, b, _]| {
            session.select_viewport_pick(Some(b), true)
        }),
        ("move", |session, [a, _, c]| {
            session.move_node(a, c, crate::state::DropPosition::After)
        }),
        ("reorder", |session, [a, ..]| session.reorder_node(a, 0)),
        ("reparent", |session, [a, b, _]| session.reparent_node(b, Some(a))),
        ("mark reparent source", |session, _| session.mark_reparent_source()),
        ("reparent the marked node", |session, _| {
            session.move_marked_node_into_selected()
        }),
        ("rename the selected node", |session, _| {
            session.rename_selected_node("New")
        }),
        ("flush the inspector", |session, _| {
            session.flush_selected_node_inspector("New", "0, 0, 0", "0, 0, 0, 1", "1, 1, 1")
        }),
        ("duplicate the selected node", |session, _| {
            session.duplicate_selected_node()
        }),
        ("duplicate the selection", |session, _| {
            session.duplicate_node_selection()
        }),
        ("delete the selected node", |session, _| session.delete_selected_node()),
        ("delete the selection", |session, _| session.delete_node_selection()),
        ("delete keeping children", |session, [a, ..]| {
            session.delete_node_keeping_children(a)
        }),
        ("delete nothing", |session, _| session.delete_nodes(&[])),
        ("open the selected asset", |session, _| session.open_selected_asset()),
        ("delete the selected asset", |session, _| {
            session.delete_selected_asset()
        }),
        ("instantiate the selected asset", |session, _| {
            session.instantiate_selected_node_asset()
        }),
        ("create an asset folder", |session, _| {
            session.create_and_select_asset_folder()
        }),
    ];
    let temp = tempfile::tempdir().unwrap();
    let (mut session, nodes) = with_three_nodes(&temp.path().join("sample-project"));
    for (name, command) in commands {
        let builds = EditorSession::snapshot_builds();

        let result = command(&mut session, &nodes);

        assert_eq!(EditorSession::snapshot_builds(), builds, "{name}: {result:?}");
    }
}
