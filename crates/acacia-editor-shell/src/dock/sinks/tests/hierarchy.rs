use super::*;

#[test]
fn script_field_sets_script_flag_on_row() {
    let mut field = ref_field("text", "3");
    field.is_script = true;
    let row = inspector_row(&field, &options(&[], &[]));

    assert!(row.script);
    assert_eq!(row.editor_kind.as_str(), "text");
    assert_eq!(row.value.as_str(), "3");
}

#[test]
fn component_field_leaves_script_flag_clear_on_row() {
    let field = ref_field("text", "3");
    let row = inspector_row(&field, &options(&[], &[]));

    assert!(!row.script);
}

#[test]
fn script_array_header_row_carries_script_flag_for_routing() {
    // The "array-header" row of a script array must keep `script` set so the
    // inspector's add button routes `edit-array` to the script-array path
    // ("script") rather than the component-array path.
    let mut field = ref_field("array-header", "2");
    field.is_script = true;
    field.name = "Scores".to_string();
    field.field_key = "scores".to_string();
    let row = inspector_row(&field, &options(&[], &[]));

    assert!(row.script);
    assert_eq!(row.editor_kind.as_str(), "array-header");
    assert_eq!(row.field_key.as_str(), "scores");
    assert_eq!(row.array_index, -1);
}

#[test]
fn script_array_element_row_carries_script_flag_and_index() {
    // An expanded script array element row keeps `script` set (so its value
    // commit routes to `edit-script-field` via `name[i]`) and carries its
    // index (so the move/remove buttons route to the script-array path).
    let mut field = ref_field("int", "20");
    field.is_script = true;
    field.name = "[1]".to_string();
    field.field_key = "scores[1]".to_string();
    field.array_index = 1;
    let row = inspector_row(&field, &options(&[], &[]));

    assert!(row.script);
    assert_eq!(row.editor_kind.as_str(), "int");
    assert_eq!(row.field_key.as_str(), "scores[1]");
    assert_eq!(row.array_index, 1);
}

#[test]
fn flatten_is_pre_order_depth_annotated_and_order_respecting() {
    let nodes = vec![
        node("root", "Root", None, 0),
        node("child-b", "ChildB", Some("root"), 1),
        node("child-a", "ChildA", Some("root"), 0),
        node("grandchild", "Grandchild", Some("child-b"), 0),
    ];

    let rows = flatten_hierarchy(
        &nodes,
        "",
        &HashSet::new(),
        &HashSet::new(),
        "",
        &HashMap::new(),
    );

    let observed = rows
        .iter()
        .map(|row| (row.id.as_str().to_string(), row.depth))
        .collect::<Vec<_>>();
    assert_eq!(
        observed,
        vec![
            ("root".to_string(), 0),
            ("child-a".to_string(), 1),
            ("child-b".to_string(), 1),
            ("grandchild".to_string(), 2),
        ],
        "expected pre-order traversal with siblings sorted by order and correct depths"
    );
    // Index mirrors visible position; has-children is set on the branch nodes.
    assert_eq!(
        rows.iter().map(|row| row.index).collect::<Vec<_>>(),
        vec![0, 1, 2, 3]
    );
    let has_children = rows
        .iter()
        .filter(|row| row.has_children)
        .map(|row| row.id.as_str().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        has_children,
        vec!["root".to_string(), "child-b".to_string()]
    );
}

#[test]
fn flatten_marks_selected_node() {
    let nodes = vec![
        node("root", "Root", None, 0),
        node("child", "Child", Some("root"), 0),
    ];

    let rows = flatten_hierarchy(
        &nodes,
        "child",
        &HashSet::new(),
        &HashSet::new(),
        "",
        &HashMap::new(),
    );

    let selected = rows
        .iter()
        .filter(|row| row.selected)
        .map(|row| row.id.as_str().to_string())
        .collect::<Vec<_>>();
    assert_eq!(selected, vec!["child".to_string()]);
}

#[test]
fn flatten_skips_collapsed_subtrees() {
    let nodes = vec![
        node("root", "Root", None, 0),
        node("branch", "Branch", Some("root"), 0),
        node("leaf", "Leaf", Some("branch"), 0),
    ];
    let collapsed = HashSet::from(["branch".to_string()]);

    let rows = flatten_hierarchy(&nodes, "", &collapsed, &HashSet::new(), "", &HashMap::new());

    let ids = rows
        .iter()
        .map(|row| row.id.as_str().to_string())
        .collect::<Vec<_>>();
    assert_eq!(ids, vec!["root".to_string(), "branch".to_string()]);
    let branch = rows.iter().find(|row| row.id.as_str() == "branch").unwrap();
    assert!(
        branch.has_children,
        "a collapsed node still reports it has children"
    );
    assert!(
        !branch.expanded,
        "the collapsed node is marked not-expanded"
    );
}

#[test]
fn flatten_carries_node_issue_summary_in_tree_and_filter_modes() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_component_manifest(acacia_api_manifest::DescriptorManifest::new());
    let mut node = node("root", "Root", None, 0);
    node.components.insert(
        "SpriteRenderer2D".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_nodes(vec![node]);
    let snapshot = state.snapshot();
    let issues = hierarchy_issue_summaries(&snapshot.diagnostics);

    let rows = flatten_hierarchy(
        &snapshot.nodes,
        "",
        &HashSet::new(),
        &HashSet::new(),
        "",
        &issues,
    );
    assert_eq!(rows[0].issue_count, 1);
    assert!(rows[0].issue_tooltip.contains("SpriteRenderer2D"));

    let filtered = flatten_hierarchy(
        &snapshot.nodes,
        "",
        &HashSet::new(),
        &HashSet::new(),
        "root",
        &issues,
    );
    assert_eq!(filtered[0].issue_count, 1);
    assert!(filtered[0].issue_tooltip.contains("SpriteRenderer2D"));
}

#[test]
fn flatten_multi_selection_highlights_active_and_every_set_member() {
    let nodes = vec![
        node("root", "Root", None, 0),
        node("a", "A", Some("root"), 0),
        node("b", "B", Some("root"), 1),
    ];
    let selected = HashSet::from(["a".to_string(), "b".to_string()]);

    // The set is session-authoritative and carries the active node (the session
    // invariant), so every member highlights.
    let rows = flatten_hierarchy(&nodes, "a", &HashSet::new(), &selected, "", &HashMap::new());
    let highlighted = rows
        .iter()
        .filter(|row| row.selected)
        .map(|row| row.id.as_str().to_string())
        .collect::<Vec<_>>();
    assert_eq!(highlighted, vec!["a".to_string(), "b".to_string()]);

    // A single selection (set holds only the active node) highlights just that
    // row. The active id always highlights on its own -- there is no gate on the
    // set containing it, since the session guarantees membership.
    let rows = flatten_hierarchy(
        &nodes,
        "a",
        &HashSet::new(),
        &HashSet::from(["a".to_string()]),
        "",
        &HashMap::new(),
    );
    let highlighted = rows
        .iter()
        .filter(|row| row.selected)
        .map(|row| row.id.as_str().to_string())
        .collect::<Vec<_>>();
    assert_eq!(highlighted, vec!["a".to_string()]);
}

#[test]
fn flatten_filter_matches_name_and_scripts_as_flat_list() {
    let nodes = vec![
        Node::new("root", "Root").with_parent_id(None).with_order(0),
        node_with_scripts("cam", "MainCamera", Some("root"), 0, &["CameraDriver"]),
        node_with_scripts("light", "KeyLight", Some("root"), 1, &["LightRig"]),
    ];

    // Name substring (case-insensitive), flattened to depth 0.
    let rows = flatten_hierarchy(
        &nodes,
        "",
        &HashSet::new(),
        &HashSet::new(),
        "cam",
        &HashMap::new(),
    );
    let ids = rows
        .iter()
        .map(|row| (row.id.as_str().to_string(), row.depth))
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![("cam".to_string(), 0)]);

    // `s:` prefix matches attached script names.
    let rows = flatten_hierarchy(
        &nodes,
        "",
        &HashSet::new(),
        &HashSet::new(),
        "s:light",
        &HashMap::new(),
    );
    let ids = rows
        .iter()
        .map(|row| row.id.as_str().to_string())
        .collect::<Vec<_>>();
    assert_eq!(ids, vec!["light".to_string()]);
}

#[test]
fn flatten_filter_matches_scripts_and_reports_script_count() {
    let nodes = vec![
        node("root", "Root", None, 0),
        node_with_scripts(
            "scripted",
            "ControllerHost",
            Some("root"),
            0,
            &["PlayerController", "InventoryView"],
        ),
        node("plain", "Plain", Some("root"), 1),
    ];

    let rows = flatten_hierarchy(
        &nodes,
        "",
        &HashSet::new(),
        &HashSet::new(),
        "s:player",
        &HashMap::new(),
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id.as_str(), "scripted");
    assert_eq!(rows[0].script_count, 2);

    let rows = flatten_hierarchy(
        &nodes,
        "",
        &HashSet::new(),
        &HashSet::new(),
        "inventory",
        &HashMap::new(),
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id.as_str(), "scripted");
    assert_eq!(rows[0].script_count, 2);
}

#[test]
fn flatten_filter_still_honors_multi_selection_highlight() {
    let nodes = vec![
        node("root", "Root", None, 0),
        node("ax", "Alpha", Some("root"), 0),
        node("ay", "Alphabet", Some("root"), 1),
    ];
    let selected = HashSet::from(["ax".to_string(), "ay".to_string()]);

    // Filter narrows to the two "alpha*" matches; the multi-selection set is
    // honored within the filtered flat list when active is a member.
    let rows = flatten_hierarchy(
        &nodes,
        "ax",
        &HashSet::new(),
        &selected,
        "alpha",
        &HashMap::new(),
    );
    let highlighted = rows
        .iter()
        .filter(|row| row.selected)
        .map(|row| row.id.as_str().to_string())
        .collect::<Vec<_>>();
    assert_eq!(highlighted, vec!["ax".to_string(), "ay".to_string()]);
}

#[test]
fn node_kind_icon_token_maps_known_components_to_hierarchy_glyphs() {
    // Mirrors asset_kind_icon_maps_known_kinds_to_heroicon_tokens: per-kind
    // hierarchy row icons (finding N7), classified from the node's attached
    // components rather than an asset's registry type. Checked in
    // most-specific-first order: camera wins over light/mesh/UI/script if a
    // node somehow carries more than one (not a real scene shape, but the
    // classifier's own precedence should stay deterministic).
    let with_component = |name: &str| {
        let mut n = node("n", "N", None, 0);
        n.components.insert(
            name.to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
        n
    };
    assert_eq!(node_kind_icon_token(&with_component("Camera3D")), "photo");
    assert_eq!(node_kind_icon_token(&with_component("Camera2D")), "photo");
    assert_eq!(
        node_kind_icon_token(&with_component("DirectionalLight3D")),
        "light-bulb"
    );
    assert_eq!(
        node_kind_icon_token(&with_component("PointLight3D")),
        "light-bulb"
    );
    assert_eq!(
        node_kind_icon_token(&with_component("SpotLight3D")),
        "light-bulb"
    );
    assert_eq!(
        node_kind_icon_token(&with_component("MeshRenderer3D")),
        "cube"
    );
    assert_eq!(
        node_kind_icon_token(&with_component("MeshFilter3D")),
        "cube"
    );
    assert_eq!(
        node_kind_icon_token(&with_component("UICanvas")),
        "rectangle-group"
    );
}

#[test]
fn node_kind_icon_token_falls_back_to_script_then_plain_document() {
    let plain = node("n", "N", None, 0);
    assert_eq!(node_kind_icon_token(&plain), "document");

    let scripted = node_with_scripts("n", "N", None, 0, &["Health"]);
    assert_eq!(node_kind_icon_token(&scripted), "document-text");
}

#[test]
fn flatten_hierarchy_rows_carry_the_node_kind_icon_token() {
    let mut camera = node("cam", "Cam", None, 0);
    camera.components.insert(
        "Camera3D".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let plain = node("plain", "Plain", None, 1);

    let rows = flatten_hierarchy(
        &[camera, plain],
        "",
        &HashSet::new(),
        &HashSet::new(),
        "",
        &HashMap::new(),
    );
    let tokens = rows
        .iter()
        .map(|row| {
            (
                row.id.as_str().to_string(),
                row.icon_token.as_str().to_string(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        tokens,
        vec![
            ("cam".to_string(), "photo".to_string()),
            ("plain".to_string(), "document".to_string()),
        ]
    );
}

// --- Profiler row builders ---
