use super::{
    undo_operations::{general_node, open_project, undo},
    *,
};
use acacia_editor_protocol::routes::api;

#[test]
fn host_routes_world_node_rename_by_node_id() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let root_id = session.snapshot().nodes[0].id.clone();
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.Rename")
            .with_argument("node", root_id.clone().into())
            .with_argument("name", "Player".into()),
    );

    assert!(response.is_success());
    assert!(
        host.session
            .snapshot()
            .nodes
            .iter()
            .any(|node| node.id == root_id && node.name == "Player")
    );
}

#[test]
fn host_rename_keeps_the_selection_and_is_one_undo_step() {
    let (_temp, _project_dir, mut host) = open_project();
    let renamed = general_node(&mut host, "Lamp", None);
    let selected = general_node(&mut host, "Door", None);
    host.session.select_node(&selected);

    let rename = |node: &str| {
        EditorHostRequest::new(api::EDITOR_SESSION_WORLD_NODES_RENAME)
            .with_argument("node", node.into())
            .with_argument("name", "Lantern".into())
    };
    let response = host.dispatch(rename(&renamed));
    assert!(response.is_success(), "{response:?}");
    let snapshot = host.session.snapshot();
    assert_eq!(snapshot.selected_node_id, selected);
    assert_eq!(snapshot.undo_label, "Rename node Lamp");
    undo(&mut host);
    assert_eq!(host.session.snapshot().undo_label, "Create node Door");

    let before = host.session.snapshot();
    let refused = host.dispatch(rename("missing"));
    assert_eq!(refused.error.unwrap().kind, EditorHostErrorKind::State);
    let after = host.session.snapshot();
    assert_eq!(after.nodes, before.nodes);
    assert_eq!(after.selected_node_id, selected);
    assert_eq!(after.undo_label, before.undo_label);
}

#[test]
fn host_routes_world_node_reparent_by_node_id() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let root_id = session.snapshot().nodes[0].id.clone();
    session.create_node();
    let first_child = session.snapshot().selected_node_id.clone();
    session.select_node(&root_id);
    session.create_node();
    let second_child = session.snapshot().selected_node_id.clone();
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.Reparent")
            .with_argument("node", second_child.clone().into())
            .with_argument("newParent", first_child.clone().into()),
    );

    assert!(response.is_success());
    assert!(
        host.session
            .snapshot()
            .nodes
            .iter()
            .any(|node| { node.id == second_child && node.parent_id.as_deref() == Some(first_child.as_str()) })
    );
}

#[test]
fn host_reparent_requires_node_argument() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.Reparent"));

    assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
}

/// A `dimension = "general"` create option produces a top-level general node
/// (no parent, so no inheritance) that the snapshot reflects and that
/// serializes with no transform table of any kind.
#[test]
fn host_create_node_dimension_general_at_top_level() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    // Clear any default selection so the no-parent create lands at top level
    // instead of inheriting the 3D root's kind.
    session.select_nodes(&[]);
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.CreateNode").with_argument(
            "options",
            object([("name", "Manager".into()), ("dimension", "general".into())]),
        ),
    );

    assert!(response.is_success(), "general create succeeds: {response:?}");
    let node_id = response.value.unwrap().as_str().unwrap().to_string();

    // GetNode reflects the new node id at top level.
    let fetched = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.GetNode")
            .with_argument("node", node_id.clone().into()),
    );
    assert!(fetched.is_success());
    let fetched_value = fetched.value.unwrap();
    assert_eq!(string_field(&fetched_value, "node"), node_id);
    assert!(matches!(
        object_field_value(&fetched_value, "parent"),
        EditorHostValue::Null
    ));

    let node = host
        .session
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .cloned()
        .expect("created node is in the snapshot");
    assert_eq!(node.dimension(), NodeDimension::General);
    assert!(node.parent_id.is_none());
    // The saved node carries no transform table of any kind.
    let saved = node.to_node_data().expect("general node serializes");
    assert!(saved.transform_3d.is_none());
    assert!(saved.transform_2d.is_none());
    assert_eq!(saved.dimension.as_deref(), Some("general"));
}

/// A `dimension = "2d"` create option produces a top-level 2D node carrying a
/// `transform_2d` table.
#[test]
fn host_create_node_dimension_2d_at_top_level() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.select_nodes(&[]);
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.CreateNode").with_argument(
            "options",
            object([("name", "Sprite Root".into()), ("dimension", "2d".into())]),
        ),
    );

    assert!(response.is_success(), "2D create succeeds: {response:?}");
    let node_id = response.value.unwrap().as_str().unwrap().to_string();

    let node = host
        .session
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .cloned()
        .expect("created node is in the snapshot");
    assert_eq!(node.dimension(), NodeDimension::D2);
    let saved = node.to_node_data().expect("2D node serializes");
    assert!(saved.transform_2d.is_some());
    assert!(saved.transform_3d.is_none());
    assert_eq!(saved.dimension.as_deref(), Some("2d"));
}

#[test]
fn find_all_by_name_returns_matches_in_hierarchy_order() {
    crate::initialize_editor_registry();
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let root_a = Node::new("root-a", "Container").with_order(0);
    let root_b = Node::new("root-b", "Beacon").with_order(1);
    let child_a_second = Node::new("child-a-2", "Beacon")
        .with_parent_id(Some("root-a".into()))
        .with_order(1);
    let child_a_first = Node::new("child-a-1", "Beacon")
        .with_parent_id(Some("root-a".into()))
        .with_order(0);
    let grandchild = Node::new("grandchild", "Beacon")
        .with_parent_id(Some("child-a-1".into()))
        .with_order(0);
    // Stored out of hierarchy order to prove preorder traversal governs order.
    state.set_nodes(vec![root_b, root_a, child_a_second, grandchild, child_a_first]);

    let mut host = EditorFixture::with_session(EditorSession::from_state(state));
    let found = host.dispatch(
        EditorHostRequest::new(api::EDITOR_SESSION_WORLD_NODES_FIND_ALL_BY_NAME).with_argument("name", "Beacon".into()),
    );
    assert!(found.is_success(), "{found:?}");
    let ids: Vec<&str> = match found.value.as_ref().unwrap() {
        EditorHostValue::List(items) => items.iter().map(|item| item.as_str().unwrap()).collect(),
        other => panic!("expected list, got {other:?}"),
    };
    assert_eq!(ids, vec!["child-a-1", "grandchild", "child-a-2", "root-b"]);

    let first = host.dispatch(
        EditorHostRequest::new(api::EDITOR_SESSION_WORLD_NODES_FIND_BY_NAME).with_argument("name", "Beacon".into()),
    );
    assert!(first.is_success(), "{first:?}");
    assert_eq!(first.value, Some(EditorHostValue::String("child-a-1".into())));

    let missing = host.dispatch(
        EditorHostRequest::new(api::EDITOR_SESSION_WORLD_NODES_FIND_ALL_BY_NAME)
            .with_argument("name", "Missing".into()),
    );
    assert!(missing.is_success(), "{missing:?}");
    assert_eq!(missing.value, Some(EditorHostValue::List(Vec::new())));
}

#[test]
fn array_edit_resolves_component_descriptor_keys() {
    crate::initialize_editor_registry();
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Waypoints").unwrap(),
        "Waypoints",
        "Waypoints",
        ComponentCategory::Custom("test".into()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields.push(acacia_api_desc::FieldDescriptor::new(
        "stops",
        FieldType::Array {
            element: Box::new(FieldType::I32),
        },
    ));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let mut node = Node::new("n1", "Path");
    let mut table = acacia_binary::Table::new();
    table.insert(
        "stops".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Integer(10),
            acacia_binary::Value::Integer(20),
        ]),
    );
    node.components
        .insert("Waypoints".to_string(), acacia_binary::Value::Table(table));

    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    state.set_component_manifest(manifest);
    state.set_nodes(vec![node]);
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));

    let component_ref = object([("stableId", "acacia.test.Waypoints".into())]);
    let inserted = host.dispatch(
        EditorHostRequest::new(api::EDITOR_SESSION_INSPECTOR_ARRAY_EDIT)
            .with_argument("node", "n1".into())
            .with_argument("componentType", component_ref.clone())
            .with_argument("path", "stops".into())
            .with_argument("op", "insert".into()),
    );
    assert!(inserted.is_success(), "{inserted:?}");
    let moved = host.dispatch(
        EditorHostRequest::new(api::EDITOR_SESSION_INSPECTOR_ARRAY_EDIT)
            .with_argument("node", "n1".into())
            .with_argument("componentType", component_ref.clone())
            .with_argument("path", "stops".into())
            .with_argument("op", "move".into())
            .with_argument("from", EditorHostValue::I64(0))
            .with_argument("to", EditorHostValue::I64(2)),
    );
    assert!(moved.is_success(), "{moved:?}");
    let removed = host.dispatch(
        EditorHostRequest::new(api::EDITOR_SESSION_INSPECTOR_ARRAY_EDIT)
            .with_argument("node", "n1".into())
            .with_argument("componentType", component_ref)
            .with_argument("path", "stops".into())
            .with_argument("op", "remove".into())
            .with_argument("index", EditorHostValue::I64(1)),
    );
    assert!(removed.is_success(), "{removed:?}");

    let snapshot = host.session.snapshot();
    let stored = snapshot.nodes.iter().find(|node| node.id == "n1").unwrap();
    assert!(!stored.components.contains_key("acacia.test.Waypoints"));
    assert_eq!(
        stored.components["Waypoints"]["stops"],
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Integer(20),
            acacia_binary::Value::Integer(10),
        ])
    );
}
