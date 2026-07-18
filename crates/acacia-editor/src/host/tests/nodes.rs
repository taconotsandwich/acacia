use super::*;

#[test]
fn host_routes_world_node_rename_by_node_id() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let root_id = service.snapshot().nodes[0].id.clone();
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldNodes.Rename")
            .with_argument("node", root_id.clone().into())
            .with_argument("name", "Player".into()),
    );

    assert!(response.is_success());
    assert!(host
        .service()
        .snapshot()
        .nodes
        .iter()
        .any(|node| node.id == root_id && node.name == "Player"));
}

#[test]
fn host_routes_world_node_reparent_by_node_id() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let root_id = service.snapshot().nodes[0].id.clone();
    service.create_node();
    let first_child = service.snapshot().selected_node_id.clone();
    service.select_node(&root_id);
    service.create_node();
    let second_child = service.snapshot().selected_node_id.clone();
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldNodes.Reparent")
            .with_argument("node", second_child.clone().into())
            .with_argument("newParent", first_child.clone().into()),
    );

    assert!(response.is_success());
    assert!(host.service().snapshot().nodes.iter().any(|node| {
        node.id == second_child && node.parent_id.as_deref() == Some(first_child.as_str())
    }));
}

#[test]
fn host_reparent_requires_node_argument() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.World.WorldNodes.Reparent",
    ));

    assert_eq!(
        response.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}

/// A `dimension = "general"` create option produces a top-level general node
/// (no parent, so no inheritance) that the snapshot reflects and that
/// serializes with no transform table of any kind.
#[test]
fn host_create_node_dimension_general_at_top_level() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    // Clear any default selection so the no-parent create lands at top level
    // instead of inheriting the 3D root's kind.
    service.select_nodes(&[]);
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([
                ("name", "Manager".to_string().into()),
                ("dimension", "general".to_string().into()),
            ]),
        ),
    );

    assert!(
        response.is_success(),
        "general create succeeds: {response:?}"
    );
    let node_id = response.value.unwrap().as_str().unwrap().to_string();

    // GetNode reflects the new node id at top level.
    let fetched = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetNode")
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
        .service()
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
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
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    service.select_nodes(&[]);
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([
                ("name", "Sprite Root".to_string().into()),
                ("dimension", "2d".to_string().into()),
            ]),
        ),
    );

    assert!(response.is_success(), "2D create succeeds: {response:?}");
    let node_id = response.value.unwrap().as_str().unwrap().to_string();

    let node = host
        .service()
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("created node is in the snapshot");
    assert_eq!(node.dimension(), NodeDimension::D2);
    let saved = node.to_node_data().expect("2D node serializes");
    assert!(saved.transform_2d.is_some());
    assert!(saved.transform_3d.is_none());
    assert_eq!(saved.dimension.as_deref(), Some("2d"));
}
