use super::*;

#[test]
fn host_get_transform_2d_node_returns_planar_values() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    let node_id = create_top_level_node(&mut host, "2d");

    let set = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.SetTransform2D")
            .with_argument("node", node_id.clone().into())
            .with_argument(
                "transform",
                transform_2d_argument([3.0, 4.0], 1.25, [2.0, 5.0]),
            ),
    );
    assert!(set.is_success(), "set 2D transform: {set:?}");

    let got = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.GetTransform2D")
            .with_argument("node", node_id.into()),
    );
    let value = got.value.expect("2D node has a transform");
    assert_eq!(f64_vec(&value, "position"), vec![3.0, 4.0]);
    assert_eq!(f64_vec(&value, "scale"), vec![2.0, 5.0]);
    assert_eq!(f64_field(&value, "rotation"), 1.25);
}

/// GetTransform2D on a general node is a clean State error with the campaign's
/// no-transform phrasing -- a general node has no transform of any kind.
#[test]
fn host_get_transform_2d_general_node_errors() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    let node_id = create_top_level_node(&mut host, "general");

    let got = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.GetTransform2D")
            .with_argument("node", node_id.into()),
    );
    let error = got.error.expect("general node has no transform");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(
        error
            .message
            .contains("a general node has no transform of any kind"),
        "phrasing: {}",
        error.message
    );
}

/// SetTransform2D on a 2D node writes `transform_2d` directly, serializes
/// without a 3D table, and is undoable through the shared World command path.
#[test]
fn host_set_transform_2d_node_writes_transform_2d_directly_and_is_undoable() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    let node_id = create_top_level_node(&mut host, "2d");

    let set = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.SetTransform2D")
            .with_argument("node", node_id.clone().into())
            .with_argument(
                "transform",
                transform_2d_argument([7.0, 8.0], 0.75, [3.0, 6.0]),
            ),
    );
    assert!(set.is_success(), "set 2D transform: {set:?}");

    let node = host
        .session
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("node present");
    let transform_2d = node.transform_2d.clone().expect("2D node has transform_2d");
    assert_eq!(transform_2d.position, [7.0, 8.0]);
    assert_eq!(transform_2d.scale, [3.0, 6.0]);
    assert!((transform_2d.rotation - 0.75).abs() < 1.0e-5);

    let saved = node.to_node_data().expect("2D node serializes");
    assert!(saved.transform_2d.is_some());
    assert!(saved.transform_3d.is_none());

    // The edit is undoable through the shared EditorCommand::World path.
    let undo = host.dispatch(EditorHostRequest::new("Acacia.Editor.Undo.EditorUndo.Undo"));
    assert!(undo.is_success(), "undo 2D transform: {undo:?}");
    let reverted = host
        .session
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("node present after undo");
    let reverted_2d = reverted.transform_2d.clone().unwrap_or_default();
    assert_eq!(reverted_2d.position, [0.0, 0.0]);
}

/// SetTransform2D on a general node is a clean State error and writes nothing --
/// no transform table is materialized on a marked-general node.
#[test]
fn host_set_transform_2d_general_node_errors_and_writes_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    let node_id = create_top_level_node(&mut host, "general");

    let set = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.SetTransform2D")
            .with_argument("node", node_id.clone().into())
            .with_argument(
                "transform",
                transform_2d_argument([1.0, 2.0], 0.0, [1.0, 1.0]),
            ),
    );
    let error = set.error.expect("general node rejects a transform");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(
        error
            .message
            .contains("a general node has no transform of any kind"),
        "phrasing: {}",
        error.message
    );

    // Nothing was written: the node still carries neither transform table.
    let node = host
        .session
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("node present");
    assert!(node.transform_2d.is_none());
    let saved = node.to_node_data().expect("general node serializes");
    assert!(saved.transform_2d.is_none());
    assert!(saved.transform_3d.is_none());
}

/// SetTransform3D then GetTransform3D on a 3D node returns the input that was
/// set without touching 2D storage.
#[test]
fn host_set_then_get_transform_3d_round_trips() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    let node_id = create_top_level_node(&mut host, "3d");

    let half = std::f64::consts::FRAC_PI_6;
    let position = [1.5, -2.5, 9.0];
    let rotation = [0.0, 0.0, half.sin(), half.cos()];
    let scale = [4.0, 0.5, 2.0];
    let set = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.SetTransform3D")
            .with_argument("node", node_id.clone().into())
            .with_argument(
                "transform",
                transform_3d_argument(position, rotation, scale),
            ),
    );
    assert!(set.is_success(), "set 3D transform: {set:?}");

    let got = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.GetTransform3D")
            .with_argument("node", node_id.into()),
    );
    let value = got.value.expect("3D node has a transform");
    for (got_component, expected) in f64_vec(&value, "position").into_iter().zip(position) {
        assert!((got_component - expected).abs() < 1.0e-5);
    }
    for (got_component, expected) in f64_vec(&value, "rotation").into_iter().zip(rotation) {
        assert!((got_component - expected).abs() < 1.0e-5);
    }
    for (got_component, expected) in f64_vec(&value, "scale").into_iter().zip(scale) {
        assert!((got_component - expected).abs() < 1.0e-5);
    }
}

/// Dimension-specific transform routes reject the other transform-bearing
/// dimension instead of adapting the data.
#[test]
fn host_transform_routes_reject_wrong_dimension() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    let node_2d = create_top_level_node(&mut host, "2d");
    let node_3d = create_top_level_node(&mut host, "3d");

    let get_3d_on_2d = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.GetTransform3D")
            .with_argument("node", node_2d.clone().into()),
    );
    assert_eq!(
        get_3d_on_2d.error.expect("2D is not 3D").kind,
        EditorHostErrorKind::State
    );

    let set_2d_on_3d = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.SetTransform2D")
            .with_argument("node", node_3d.into())
            .with_argument(
                "transform",
                transform_2d_argument([1.0, 2.0], 0.0, [1.0, 1.0]),
            ),
    );
    assert_eq!(
        set_2d_on_3d.error.expect("3D is not 2D").kind,
        EditorHostErrorKind::State
    );

    let old_route = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.GetTransform")
            .with_argument("node", node_2d.into()),
    );
    assert_eq!(
        old_route.error.expect("old route is removed").kind,
        EditorHostErrorKind::MissingRoute
    );
}

/// An explicit `dimension = "3d"` under a general parent nests under it: a
/// general parent accepts children of any kind.
#[test]
fn host_create_node_dimension_3d_under_general_parent_nests_under_it() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.select_nodes(&[]);
    let mut host = EditorFixture::with_session(session);

    // Create a top-level general parent first.
    let parent_response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.CreateNode")
            .with_argument("options", object([("dimension", "general".into())])),
    );
    let parent_id = parent_response.value.unwrap().as_str().unwrap().to_string();

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([
                ("parent", parent_id.clone().into()),
                ("dimension", "3d".into()),
            ]),
        ),
    );

    assert!(
        response.is_success(),
        "3D under general parent: {response:?}"
    );
    let node_id = response.value.unwrap().as_str().unwrap().to_string();
    let node = host
        .session
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("created node is in the snapshot");
    assert_eq!(node.parent_id.as_deref(), Some(parent_id.as_str()));
    assert_eq!(node.dimension(), NodeDimension::D3);
}

/// An unrecognized `dimension` value is a clean argument error that lists the
/// valid keys, not a silent fallback.
#[test]
fn host_create_node_unknown_dimension_is_invalid_argument() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.CreateNode")
            .with_argument("options", object([("dimension", "invalid".into())])),
    );

    let error = response.error.expect("unknown dimension fails");
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains("general"));
    assert!(error.message.contains("2d"));
    assert!(error.message.contains("3d"));
}

/// Omitting `dimension` is a hard argument error. The route must not infer
/// from the parent or fall back to top-level 3D.
#[test]
fn host_create_node_absent_dimension_is_invalid_argument() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.select_nodes(&[]);
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.CreateNode")
            .with_argument("options", object([("name", "Solo".into())])),
    );

    let error = response.error.expect("missing dimension fails");
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains("dimension"));
}

/// Regression (live-found): the protocol is deterministic. A CreateNode with
/// the `parent` option ABSENT lands at the top level of the open node file
/// EVEN WHEN a node is selected — it never nests under the current selection
/// the way the in-process GUI shell does. (Each create selects the new node,
/// so a selection-dependent default silently nested back-to-back creates.)
#[test]
fn host_create_node_absent_parent_ignores_selection_and_lands_top_level() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    // Select an existing node; the route must still create at top level.
    let selected = session.snapshot().nodes[0].id.clone();
    session.select_node(&selected);
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([("name", "Detached".into()), ("dimension", "3d".into())]),
        ),
    );

    assert!(response.is_success(), "absent-parent create: {response:?}");
    let node_id = response.value.unwrap().as_str().unwrap().to_string();
    let node = host
        .session
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("created node is in the snapshot");
    assert!(
        node.parent_id.is_none(),
        "absent parent must land at top level regardless of selection, got {:?}",
        node.parent_id
    );
}

/// Same determinism guarantee for an explicit JSON `null` parent: it means
/// top level, never the current selection.
#[test]
fn host_create_node_null_parent_ignores_selection_and_lands_top_level() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let selected = session.snapshot().nodes[0].id.clone();
    session.select_node(&selected);
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([
                ("name", "Detached".into()),
                ("parent", EditorHostValue::Null),
                ("dimension", "3d".into()),
            ]),
        ),
    );

    assert!(response.is_success(), "null-parent create: {response:?}");
    let node_id = response.value.unwrap().as_str().unwrap().to_string();
    let node = host
        .session
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("created node is in the snapshot");
    assert!(
        node.parent_id.is_none(),
        "null parent must land at top level regardless of selection, got {:?}",
        node.parent_id
    );
}

/// An explicit non-empty `parent` id still nests the new node under it (the
/// deterministic default only governs the absent/null case).
#[test]
fn host_create_node_explicit_parent_nests_under_it() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let parent_id = session.snapshot().nodes[0].id.clone();
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([
                ("name", "Child".into()),
                ("parent", parent_id.clone().into()),
                ("dimension", "3d".into()),
            ]),
        ),
    );

    assert!(
        response.is_success(),
        "explicit-parent create: {response:?}"
    );
    let node_id = response.value.unwrap().as_str().unwrap().to_string();
    let node = host
        .session
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("created node is in the snapshot");
    assert_eq!(node.parent_id.as_deref(), Some(parent_id.as_str()));
}

/// Regression (live-found): the create-edge failure reads as a CREATE error
/// and never leaks the transient new node id (it is rolled back and never
/// observable, so an agent that tried to GetNode it would 404). It must name
/// the parent id and both kinds, framed as "cannot create".
#[test]
fn host_create_node_edge_failure_says_create_and_hides_transient_id() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.select_nodes(&[]);
    let mut host = EditorFixture::with_session(session);

    // A top-level 3D parent, then a 2D child under it (forbidden edge).
    let parent_id = create_top_level_node(&mut host, "3d");

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([
                ("parent", parent_id.clone().into()),
                ("dimension", "2d".into()),
            ]),
        ),
    );

    let error = response.error.expect("2D under a 3D parent fails");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    // Framed as a creation error that names the parent and both kinds.
    assert!(
        error.message.contains("cannot create"),
        "message frames a create, got: {}",
        error.message
    );
    assert!(
        error.message.contains("a 2D node") && error.message.contains(&format!("{parent_id} (3D)")),
        "message names the parent id and both kinds, got: {}",
        error.message
    );
    assert!(
        !error.message.contains("reparent"),
        "a create must not be phrased as a reparent, got: {}",
        error.message
    );
    // The transient new-node id is never observable: only the root and the
    // 3D parent exist, so no third id leaked into the message. (Assert no
    // extra node was attached under the 3D parent either.)
    assert!(
        !host
            .session
            .snapshot()
            .nodes
            .iter()
            .any(|node| node.parent_id.as_deref() == Some(parent_id.as_str()))
    );
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn host_get_transform_3d_world_space_composes_the_parent_chain() {
    let temp = tempfile::tempdir().unwrap();
    let (session, _) = EditorSession::create_project(temp.path().join("project"), None).unwrap();
    let mut host = EditorFixture::with_session(session);
    let parent = create_top_level_node(&mut host, "3d");
    let child = host
        .dispatch(
            EditorHostRequest::new("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
                "options",
                object([
                    ("parent", parent.clone().into()),
                    ("dimension", "3d".into()),
                ]),
            ),
        )
        .value
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    let half = std::f64::consts::FRAC_PI_4;
    for (node, position, rotation, scale) in [
        (
            &parent,
            [10.0, 20.0, 30.0],
            [0.0, 0.0, half.sin(), half.cos()],
            [2.0, 3.0, 4.0],
        ),
        (
            &child,
            [1.0, 2.0, 3.0],
            [0.0, 0.0, 0.0, 1.0],
            [5.0, 6.0, 7.0],
        ),
    ] {
        let result = host.dispatch(
            EditorHostRequest::new("Acacia.Editor.World.WorldNodes.SetTransform3D")
                .with_argument("node", node.clone().into())
                .with_argument(
                    "transform",
                    transform_3d_argument(position, rotation, scale),
                ),
        );
        assert!(result.is_success(), "{result:?}");
    }
    for (world_space, position, scale) in [
        (false, [1.0, 2.0, 3.0], [5.0, 6.0, 7.0]),
        (true, [4.0, 22.0, 42.0], [10.0, 18.0, 28.0]),
    ] {
        let result = host.dispatch(
            EditorHostRequest::new("Acacia.Editor.World.WorldNodes.GetTransform3D")
                .with_argument("node", child.clone().into())
                .with_argument("worldSpace", world_space.into()),
        );
        let value = result.value.expect("3D transform");
        for (field, expected) in [("position", position), ("scale", scale)] {
            for (actual, expected) in f64_vec(&value, field).into_iter().zip(expected) {
                assert!(
                    (actual - expected).abs() < 1.0e-4,
                    "{field}: {actual} != {expected}"
                );
            }
        }
        let rotation = f64_vec(&value, "rotation");
        let expected = if world_space {
            vec![0.0, 0.0, half.sin(), half.cos()]
        } else {
            vec![0.0, 0.0, 0.0, 1.0]
        };
        let dot: f64 = rotation.into_iter().zip(expected).map(|(a, b)| a * b).sum();
        assert!((dot.abs() - 1.0).abs() < 1.0e-4);
    }
}
