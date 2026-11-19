use super::*;

struct GraphFixture {
    _temp: tempfile::TempDir,
    service: EditorSession,
    asset_id: String,
    source_file: PathBuf,
    node_id: NodeId,
    original_bytes: Vec<u8>,
}

fn graph_fixture() -> GraphFixture {
    let temp = tempfile::tempdir().unwrap();
    // An open resolves the project to its canonical directory, which on macOS
    // is not the symlinked temp path the test hands in, and the replay reports
    // paths under the resolved one.
    let project_dir = temp.path().canonicalize().unwrap().join("sample-project");
    let (mut service, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let source_file = project_dir.join("assets/graphs/test.acaciadata");
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

    let node_id = NodeId::new();
    let mut document =
        GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
    let mut node = GraphNode {
        id: node_id,
        kind: descriptor("test.editor.node").unwrap(),
        kind_version: 1,
        position: [12.0, 24.0],
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    };
    node.properties.insert(
        descriptor("test.editor.property").unwrap().key,
        GraphValue::F64(0.25),
    );
    document.nodes.push(node);
    let canonical = GraphSourceDocument::from_graph(document).unwrap();
    let source = String::from_utf8(canonical.source_bytes().to_vec())
        .unwrap()
        .replacen(
            "type = \"Graph\"\n",
            "type = \"Graph\"\n# editor session sentinel: preserve exactly\n",
            1,
        );
    std::fs::write(&source_file, source.as_bytes()).unwrap();
    let original_bytes = std::fs::read(&source_file).unwrap();
    GraphSourceDocument::parse(&original_bytes).unwrap();

    let refreshed = service.refresh_assets();
    assert_eq!(refreshed.status, EditorCommandStatus::Succeeded);
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/graphs/test.acaciadata")
        .unwrap()
        .id
        .clone();
    let selected = service.select_asset(&asset_id);
    assert_eq!(selected.status, EditorCommandStatus::Succeeded);
    assert!(service.graph_snapshot().is_some());

    GraphFixture {
        _temp: temp,
        service,
        asset_id,
        source_file,
        node_id,
        original_bytes,
    }
}

/// A fixture whose single node carries one property of every multi-component
/// kind (plus a scalar), so the per-component setter can be exercised against
/// each shape and against a value that has no components.
fn graph_component_fixture() -> GraphFixture {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let source_file = project_dir.join("assets/graphs/components.acaciadata");
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

    let node_id = NodeId::new();
    let mut document =
        GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
    let mut node = GraphNode {
        id: node_id,
        kind: descriptor("test.editor.node").unwrap(),
        kind_version: 1,
        position: [12.0, 24.0],
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    };
    for (key, value) in [
        ("test.editor.vec2", GraphValue::Vec2([1.0, 2.0])),
        ("test.editor.vec3", GraphValue::Vec3([1.0, 2.0, 3.0])),
        ("test.editor.vec4", GraphValue::Vec4([1.0, 2.0, 3.0, 4.0])),
        ("test.editor.color", GraphValue::Color([0.1, 0.2, 0.3, 0.4])),
        (
            "test.editor.rect",
            GraphValue::Rect([10.0, 20.0, 30.0, 40.0]),
        ),
        ("test.editor.scalar", GraphValue::F64(0.5)),
    ] {
        node.properties.insert(descriptor(key).unwrap().key, value);
    }
    document.nodes.push(node);
    let canonical = GraphSourceDocument::from_graph(document).unwrap();
    std::fs::write(&source_file, canonical.source_bytes()).unwrap();
    let original_bytes = std::fs::read(&source_file).unwrap();
    GraphSourceDocument::parse(&original_bytes).unwrap();

    let refreshed = service.refresh_assets();
    assert_eq!(refreshed.status, EditorCommandStatus::Succeeded);
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/graphs/components.acaciadata")
        .unwrap()
        .id
        .clone();
    let selected = service.select_asset(&asset_id);
    assert_eq!(selected.status, EditorCommandStatus::Succeeded);
    assert!(service.graph_snapshot().is_some());

    GraphFixture {
        _temp: temp,
        service,
        asset_id,
        source_file,
        node_id,
        original_bytes,
    }
}

/// A fixture whose two nodes both author the same enum property with different
/// variants (the primary also carries a scalar), so the option query can be
/// exercised against the distinct-values collection, a non-enum property, and
/// invalid ids.
fn graph_enum_fixture() -> GraphFixture {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let source_file = project_dir.join("assets/graphs/enums.acaciadata");
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

    let node_id = NodeId::new();
    let mut document =
        GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
    let mut primary = GraphNode {
        id: node_id,
        kind: descriptor("test.editor.node").unwrap(),
        kind_version: 1,
        position: [12.0, 24.0],
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    };
    primary.properties.insert(
        descriptor("test.editor.mode").unwrap().key,
        GraphValue::Enum(descriptor("test.editor.mode.linear").unwrap().key),
    );
    primary.properties.insert(
        descriptor("test.editor.scalar").unwrap().key,
        GraphValue::F64(0.5),
    );
    let mut secondary = GraphNode {
        id: NodeId::new(),
        kind: descriptor("test.editor.node").unwrap(),
        kind_version: 1,
        position: [220.0, 24.0],
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    };
    secondary.properties.insert(
        descriptor("test.editor.mode").unwrap().key,
        GraphValue::Enum(descriptor("test.editor.mode.nearest").unwrap().key),
    );
    document.nodes.push(primary);
    document.nodes.push(secondary);
    let canonical = GraphSourceDocument::from_graph(document).unwrap();
    std::fs::write(&source_file, canonical.source_bytes()).unwrap();
    let original_bytes = std::fs::read(&source_file).unwrap();
    GraphSourceDocument::parse(&original_bytes).unwrap();

    let refreshed = service.refresh_assets();
    assert_eq!(refreshed.status, EditorCommandStatus::Succeeded);
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/graphs/enums.acaciadata")
        .unwrap()
        .id
        .clone();
    let selected = service.select_asset(&asset_id);
    assert_eq!(selected.status, EditorCommandStatus::Succeeded);
    assert!(service.graph_snapshot().is_some());

    GraphFixture {
        _temp: temp,
        service,
        asset_id,
        source_file,
        node_id,
        original_bytes,
    }
}

#[test]
fn enum_property_options_collect_distinct_variants_with_current_selected() {
    let fixture = graph_enum_fixture();
    let options = fixture
        .service
        .graph_node_property_options(&fixture.node_id.to_string(), "test.editor.mode");
    // Both authored variants surface, sorted by descriptor key ("linear" < "nearest").
    let values: Vec<&str> = options.iter().map(|option| option.value.as_str()).collect();
    assert_eq!(
        values,
        vec!["test.editor.mode.linear", "test.editor.mode.nearest"]
    );
    // The label is the title-cased leaf segment (matching the create palette).
    assert_eq!(options[0].label, "Linear");
    assert_eq!(options[1].label, "Nearest");
    // The primary node's current value is the one flagged selected.
    assert!(options[0].selected);
    assert!(!options[1].selected);
}

#[test]
fn non_enum_property_has_no_options() {
    let fixture = graph_enum_fixture();
    // A scalar property is not an enum, so the popover never opens.
    assert!(
        fixture
            .service
            .graph_node_property_options(&fixture.node_id.to_string(), "test.editor.scalar")
            .is_empty()
    );
}

#[test]
fn enum_options_reject_invalid_ids_without_error() {
    let fixture = graph_enum_fixture();
    let node = fixture.node_id.to_string();
    // An unparseable node id, an unknown-but-valid property, and a well-formed
    // but absent node all yield no options -- never a panic or an error.
    assert!(
        fixture
            .service
            .graph_node_property_options("not-a-node", "test.editor.mode")
            .is_empty()
    );
    assert!(
        fixture
            .service
            .graph_node_property_options(&node, "test.editor.unknown")
            .is_empty()
    );
    assert!(
        fixture
            .service
            .graph_node_property_options(&NodeId::new().to_string(), "test.editor.mode")
            .is_empty()
    );
}

#[test]
fn graph_frame_uses_projection_coordinates_without_authoring_a_change() {
    let mut fixture = graph_fixture();
    fixture
        .service
        .select_graph_element(Some(GraphElementId::Node(fixture.node_id)), false);
    let source_before = std::fs::read(&fixture.source_file).unwrap();
    let history_before = fixture.service.snapshot().undo_label;
    let viewport = [640.0, 360.0];
    let projection_origin = [228.0, 216.0];

    let result = fixture
        .service
        .frame_graph_selection_in_viewport(viewport, projection_origin);

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let snapshot = fixture.service.graph_snapshot().unwrap();
    let node = snapshot.document.node(fixture.node_id).unwrap();
    let size = node.authored_size.unwrap_or([220.0, 128.0]);
    let projected_center = [
        node.position[0] + size[0] * 0.5 + projection_origin[0],
        node.position[1] + size[1] * 0.5 + projection_origin[1],
    ];
    let screen_center = [
        snapshot.view.pan[0] + projected_center[0] * snapshot.view.zoom,
        snapshot.view.pan[1] + projected_center[1] * snapshot.view.zoom,
    ];
    assert!((screen_center[0] - viewport[0] * 0.5).abs() < 0.001);
    assert!((screen_center[1] - viewport[1] * 0.5).abs() < 0.001);
    assert_eq!(std::fs::read(&fixture.source_file).unwrap(), source_before);
    assert_eq!(fixture.service.snapshot().undo_label, history_before);
}

#[test]
fn graph_edit_journals_exact_bytes_and_reloads_undo_redo_session() {
    let mut fixture = graph_fixture();
    fixture
        .service
        .select_graph_element(Some(GraphElementId::Node(fixture.node_id)), false);
    fixture.service.set_graph_viewport([80.0, -32.0], 1.5);

    let mut positions = BTreeMap::new();
    positions.insert(fixture.node_id, [300.0, 140.0]);
    let (result, outcome) = fixture
        .service
        .move_graph_nodes("Move test Graph node", positions);

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let outcome = outcome.unwrap();
    assert!(matches!(outcome.import_state, GraphImportState::Failed(_)));
    let edited_bytes = std::fs::read(&fixture.source_file).unwrap();
    assert_ne!(edited_bytes, fixture.original_bytes);
    assert!(
        String::from_utf8_lossy(&edited_bytes)
            .contains("# editor session sentinel: preserve exactly")
    );
    let edited = fixture.service.graph_snapshot().unwrap();
    assert_eq!(
        edited.document.node(fixture.node_id).unwrap().position,
        [300.0, 140.0]
    );
    assert_eq!(edited.view.pan, [80.0, -32.0]);
    assert_eq!(edited.view.zoom, 1.5);
    assert!(
        edited
            .view
            .selection
            .contains(&GraphElementId::Node(fixture.node_id))
    );

    let undone = fixture.service.undo();
    assert_eq!(undone.status, EditorCommandStatus::Succeeded);
    let replay = undone.history_replay.unwrap();
    assert_eq!(replay.transaction_id, outcome.transaction_id);
    assert_eq!(
        replay.affected_asset_ids,
        vec![fixture.asset_id.parse().unwrap()]
    );
    assert!(replay.affected_paths.contains(&fixture.source_file));
    assert_eq!(
        std::fs::read(&fixture.source_file).unwrap(),
        fixture.original_bytes
    );
    let restored = fixture.service.graph_snapshot().unwrap();
    assert_eq!(
        restored.document.node(fixture.node_id).unwrap().position,
        [12.0, 24.0]
    );
    assert_eq!(restored.view.pan, [80.0, -32.0]);
    assert!(
        restored
            .view
            .selection
            .contains(&GraphElementId::Node(fixture.node_id))
    );

    let redone = fixture.service.redo();
    assert_eq!(redone.status, EditorCommandStatus::Succeeded);
    assert_eq!(
        redone.history_replay.unwrap().transaction_id,
        outcome.transaction_id
    );
    assert_eq!(std::fs::read(&fixture.source_file).unwrap(), edited_bytes);
    assert_eq!(
        fixture
            .service
            .graph_snapshot()
            .unwrap()
            .document
            .node(fixture.node_id)
            .unwrap()
            .position,
        [300.0, 140.0]
    );
}

#[test]
fn graph_edit_detects_external_source_change_and_reload_preserves_view() {
    let mut fixture = graph_fixture();
    fixture
        .service
        .select_graph_element(Some(GraphElementId::Node(fixture.node_id)), false);
    fixture.service.set_graph_viewport([16.0, 48.0], 0.75);
    let old_snapshot = fixture.service.graph_snapshot().unwrap();

    let mut externally_changed = fixture.original_bytes.clone();
    externally_changed.extend_from_slice(b"\n# changed outside the Graph editor\n");
    std::fs::write(&fixture.source_file, &externally_changed).unwrap();

    let mut positions = BTreeMap::new();
    positions.insert(fixture.node_id, [999.0, 999.0]);
    let (result, outcome) = fixture
        .service
        .move_graph_nodes("Move after conflict", positions);
    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Asset));
    assert!(
        result
            .message
            .contains("changed outside this editor session")
    );
    assert!(outcome.is_none());
    assert_eq!(
        std::fs::read(&fixture.source_file).unwrap(),
        externally_changed
    );
    assert_eq!(
        fixture.service.graph_snapshot().unwrap().source_hash,
        old_snapshot.source_hash
    );

    let reloaded = fixture.service.reload_graph_asset();
    assert_eq!(reloaded.status, EditorCommandStatus::Succeeded);
    let snapshot = fixture.service.graph_snapshot().unwrap();
    assert_eq!(
        snapshot.source_hash,
        acacia_asset::hash_bytes(&externally_changed)
    );
    assert_eq!(snapshot.view.pan, [16.0, 48.0]);
    assert_eq!(snapshot.view.zoom, 0.75);
    assert!(
        snapshot
            .view
            .selection
            .contains(&GraphElementId::Node(fixture.node_id))
    );
}

#[test]
fn deleting_selected_graph_element_prunes_transient_selection() {
    let mut fixture = graph_fixture();
    fixture
        .service
        .select_graph_element(Some(GraphElementId::Node(fixture.node_id)), false);

    let (result, _) = fixture
        .service
        .delete_graph_elements(vec![GraphElementId::Node(fixture.node_id)]);

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let snapshot = fixture.service.graph_snapshot().unwrap();
    assert!(snapshot.document.nodes.is_empty());
    assert!(snapshot.view.selection.is_empty());
    assert!(snapshot.view.primary.is_none());
}

#[test]
fn html_control_property_text_is_typed_and_transactional() {
    let mut fixture = graph_fixture();

    let (result, outcome) = fixture.service.set_graph_node_property_by_text(
        &fixture.node_id.to_string(),
        "test.editor.property",
        "0.75",
    );

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(outcome.is_some());
    assert_eq!(
        fixture
            .service
            .graph_snapshot()
            .unwrap()
            .document
            .node(fixture.node_id)
            .unwrap()
            .properties
            .get(&DescriptorKey::new("test.editor.property").unwrap()),
        Some(&GraphValue::F64(0.75))
    );

    let invalid = fixture.service.set_graph_node_property_by_text(
        &fixture.node_id.to_string(),
        "test.editor.property",
        "NaN",
    );
    assert_eq!(invalid.0.status, EditorCommandStatus::Failed);
    assert_eq!(
        fixture
            .service
            .graph_snapshot()
            .unwrap()
            .document
            .node(fixture.node_id)
            .unwrap()
            .properties
            .get(&DescriptorKey::new("test.editor.property").unwrap()),
        Some(&GraphValue::F64(0.75))
    );
}

fn component_property(fixture: &mut GraphFixture, property: &str) -> Option<GraphValue> {
    fixture
        .service
        .graph_snapshot()
        .unwrap()
        .document
        .node(fixture.node_id)
        .unwrap()
        .properties
        .get(&DescriptorKey::new(property).unwrap())
        .cloned()
}

#[test]
fn component_edit_replaces_only_the_targeted_component() {
    let mut fixture = graph_component_fixture();
    let node = fixture.node_id.to_string();

    // (property, component index, typed text, full value expected afterwards).
    let cases = [
        ("test.editor.vec2", 1, "9", GraphValue::Vec2([1.0, 9.0])),
        (
            "test.editor.vec3",
            2,
            "9",
            GraphValue::Vec3([1.0, 2.0, 9.0]),
        ),
        (
            "test.editor.vec4",
            0,
            "9",
            GraphValue::Vec4([9.0, 2.0, 3.0, 4.0]),
        ),
        (
            "test.editor.color",
            3,
            "0.75",
            GraphValue::Color([0.1, 0.2, 0.3, 0.75]),
        ),
        (
            "test.editor.rect",
            2,
            "99",
            GraphValue::Rect([10.0, 20.0, 99.0, 40.0]),
        ),
    ];
    for (property, component, text, expected) in cases {
        let (result, outcome) = fixture
            .service
            .set_graph_node_property_component_by_text(&node, property, component, text);
        assert_eq!(result.status, EditorCommandStatus::Succeeded, "{property}");
        assert!(outcome.is_some(), "{property}");
        assert_eq!(
            component_property(&mut fixture, property),
            Some(expected),
            "{property}"
        );
    }
}

#[test]
fn component_edit_rejects_out_of_range_component() {
    let mut fixture = graph_component_fixture();
    let node = fixture.node_id.to_string();

    let (result, outcome) = fixture.service.set_graph_node_property_component_by_text(
        &node,
        "test.editor.vec3",
        3,
        "9",
    );

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert!(outcome.is_none());
    assert_eq!(
        component_property(&mut fixture, "test.editor.vec3"),
        Some(GraphValue::Vec3([1.0, 2.0, 3.0]))
    );
}

#[test]
fn component_edit_rejects_unparseable_and_non_finite_text() {
    let mut fixture = graph_component_fixture();
    let node = fixture.node_id.to_string();

    for text in ["not-a-number", "NaN"] {
        let (result, outcome) = fixture.service.set_graph_node_property_component_by_text(
            &node,
            "test.editor.vec2",
            0,
            text,
        );
        assert_eq!(result.status, EditorCommandStatus::Failed, "{text}");
        assert!(outcome.is_none(), "{text}");
        assert_eq!(
            component_property(&mut fixture, "test.editor.vec2"),
            Some(GraphValue::Vec2([1.0, 2.0])),
            "{text}"
        );
    }
}

#[test]
fn component_edit_rejects_scalar_property() {
    let mut fixture = graph_component_fixture();
    let node = fixture.node_id.to_string();

    let (result, outcome) = fixture.service.set_graph_node_property_component_by_text(
        &node,
        "test.editor.scalar",
        0,
        "9",
    );

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert!(outcome.is_none());
    assert_eq!(
        component_property(&mut fixture, "test.editor.scalar"),
        Some(GraphValue::F64(0.5))
    );
}
