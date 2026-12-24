#[test]
fn edit_node_asset_node_field_journaled_rewrites_node_file() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let node_id = Uuid::from_u128(0x2222);
    let node_file = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x1111),
            name: "Card".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: node_id,
            name: "Card".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };
    let (_, path) = write_node_asset(&service, &mut state, "card", &node_file).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    let file = project_dir.join(&path);

    let operation = edit_node_asset_node_field_journaled(
        &service,
        &mut state,
        &asset_id,
        &node_id.to_string(),
        "name",
        "Renamed Card",
    )
    .unwrap();

    assert!(operation.has_effect());
    let edited = std::fs::read_to_string(&file).unwrap();
    assert!(edited.contains("name = \"Renamed Card\""));

    operation.undo(&service).unwrap();
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains("name = \"Card\""));

    operation.redo(&service).unwrap();
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains("name = \"Renamed Card\""));
}

#[test]
fn edit_node_asset_node_field_rejects_noncanonical_registry_type() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let node_id = Uuid::from_u128(0x2222);
    let node_file = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x1111),
            name: "Card".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: node_id,
            name: "Card".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };
    let relative_path = "assets/node-assets/card.acacia";
    let node_path = project_dir.join(relative_path);
    std::fs::create_dir_all(node_path.parent().unwrap()).unwrap();
    write_node_file(&node_path, &node_file).unwrap();
    let mut registry = AssetRegistry::new();
    let asset_id = test_importer_catalog("node", "acacia", ImportStage::Source)
        .register_imported_source(
            &mut registry,
            relative_path,
            "acacia.loader.text",
        )
        .unwrap();
    write_test_registry(&project_dir, &registry);

    let result = edit_node_asset_node_field_journaled(
        &service,
        &mut state,
        &asset_id.to_string(),
        &node_id.to_string(),
        "name",
        "Renamed Card",
    );

    assert!(matches!(
        result,
        Err(EditorProjectError::NotEditableNodeAsset(id)) if id == asset_id.to_string()
    ));
    assert!(std::fs::read_to_string(node_path)
        .unwrap()
        .contains("name = \"Card\""));
}

#[test]
fn path_lookup_resolves_shell() {
    // `sh` is on PATH on every unix host the editor builds for; prove the PATH
    // walk in resolve_acacia_binary's fallback actually finds an executable.
    assert!(acacia_fs::find_executable("sh").is_some());
    assert!(acacia_fs::find_executable("definitely-not-a-real-binary-xyz").is_none());
}

