/// Verify that the TOML we produce is actually human-readable and matches the
/// format described in the architecture doc.
#[test]
fn toml_format_matches_spec() {
    let mut world = setup_world();
    let registry = setup_registry();

    let root = spawn_3d(&mut world);
    world.add_component(
        root,
        LocalTransform3D {
            position: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        root,
        Health {
            hp: 100,
            max_hp: 100,
        },
    );

    let child = spawn_3d(&mut world);
    world.add_component(
        child,
        LocalTransform3D {
            position: Vec3::new(0.0, 2.0, -5.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(child, Speed { value: 5.0 });
    world.set_parent(child, root);

    let node_file_id = Uuid::new_v4();
    let tree = save_node(
        &world,
        &registry,
        node_file_id,
        "Format Test",
        &[root, child],
    )
    .unwrap();
    let toml_str = to_toml_string(&tree).unwrap();

    // The TOML should have these structural elements per the architecture doc:
    assert!(
        toml_str.contains("[node_file]"),
        "missing [node_file] header"
    );
    assert!(
        toml_str.contains("format_version = 1"),
        "missing format_version"
    );
    assert!(toml_str.contains("[[node]]"), "missing [[node]] array");
    assert!(
        toml_str.contains("dimension = \"3d\""),
        "missing dimension key"
    );
    assert!(
        toml_str.contains("[node.transform_3d]"),
        "missing [node.transform_3d]"
    );
    assert!(
        toml_str.contains("[node.components."),
        "missing component section"
    );
    assert!(
        toml_str.contains("parent = "),
        "child node should have parent field"
    );

    // Parse it back to confirm it's valid.
    let parsed: NodeFile =
        toml::from_str(&toml_str).expect("produced TOML should parse back into NodeFile");
    assert_eq!(parsed.nodes.len(), 2);
    assert!(
        parsed.nodes[1].parent.is_some(),
        "child node should have parent UUID"
    );
}

// ---------------------------------------------------------------------------
// Batch 2 phase gate tests
// ---------------------------------------------------------------------------

/// Build a node file with 20 entities, save it, parse the TOML back, collect all
/// node UUIDs into a HashSet, and assert there are exactly 20 unique UUIDs.
#[test]
fn all_node_uuids_unique() {
    let mut world = setup_world();
    let registry = setup_registry();

    let mut entities = Vec::with_capacity(20);
    for i in 0..20 {
        let e = spawn_3d(&mut world);
        world.add_component(
            e,
            LocalTransform3D {
                position: Vec3::new(i as f32, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        entities.push(e);
    }
    for &entity in entities.iter().skip(1) {
        world.set_parent(entity, entities[0]);
    }

    let node_file_id = Uuid::new_v4();
    let tree = save_node(
        &world,
        &registry,
        node_file_id,
        "UUID Uniqueness",
        &entities,
    )
    .unwrap();
    let toml_str = to_toml_string(&tree).unwrap();

    let parsed: NodeFile = toml::from_str(&toml_str).unwrap();
    let uuid_set: HashSet<Uuid> = parsed.nodes.iter().map(|n| n.id).collect();

    assert_eq!(parsed.nodes.len(), 20, "should have 20 nodes");
    assert_eq!(uuid_set.len(), 20, "all 20 UUIDs must be unique");
}

/// Create a canonical 2-entity node file, save it to a TOML string, and snapshot
/// it. The tree uses fixed UUIDs so the snapshot is deterministic.
#[test]
fn reference_tree_toml_snapshot() {
    let root_uuid = Uuid::parse_str("10000000-0000-0000-0000-000000000001").unwrap();
    let child_uuid = Uuid::parse_str("10000000-0000-0000-0000-000000000002").unwrap();
    let tree_uuid = Uuid::parse_str("10000000-0000-0000-0000-000000000000").unwrap();

    let tree = NodeFile {
        header: NodeHeader {
            id: tree_uuid,
            name: "CanonicalTree".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            NodeData {
                id: root_uuid,
                name: "Root".into(),
                order: 0,
                parent: None,
                dimension: Some("3d".into()),
                transform_3d: Some(TransformData3D {
metadata: Default::default(),
                    position: [1.0, 2.0, 3.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                }),
                transform_2d: None,
                components: acacia_binary::Table::new(),
                scripts: acacia_binary::Table::new(),
                refs: acacia_node::SerializedReferenceTable::new(),
                instance: None,
                overrides: None,
            },
            NodeData {
                id: child_uuid,
                name: "Child".into(),
                order: 0,
                parent: Some(root_uuid),
                dimension: Some("3d".into()),
                transform_3d: Some(TransformData3D {
metadata: Default::default(),
                    position: [0.0, 1.0, 0.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                }),
                transform_2d: None,
                components: acacia_binary::Table::new(),
                scripts: acacia_binary::Table::new(),
                refs: acacia_node::SerializedReferenceTable::new(),
                instance: None,
                overrides: None,
            },
        ],
    };

    let toml_str = to_toml_string(&tree).unwrap();
    insta::assert_snapshot!(toml_str);
}

#[test]
fn missing_reference_node_asset_requires_resolver() {
    let registry = setup_registry();

    let node_uuid = Uuid::parse_str("20000000-0000-0000-0000-000000000001").unwrap();
    let tree_uuid = Uuid::parse_str("20000000-0000-0000-0000-000000000000").unwrap();

    let toml_str = format!(
        r#"[node_file]
id = "{tree_uuid}"
name = "MissingNodeAssetTree"
format_version = 1

[[node]]
id = "{node_uuid}"
name = "NodeAssetInstance"
order = 0
dimension = "3d"
instance = "reference_nodes/does_not_exist"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#,
    );

    let mut world = setup_world();
    let error = load_node(&mut world, &registry, &toml_str).unwrap_err();
    assert!(matches!(
        error,
        acacia_node::NodeError::InstanceResolverRequired(path)
            if path == "reference_nodes/does_not_exist"
    ));
    assert!(world.lookup_by_id(node_uuid).is_none());

    let parsed: NodeFile = toml::from_str(&toml_str).unwrap();
    assert_eq!(
        parsed.nodes[0].instance.as_deref(),
        Some("reference_nodes/does_not_exist"),
        "instance path must round-trip through TOML parse"
    );
}

/// Merge driver: simulate two developers editing different nodes concurrently.
#[test]
fn merge_concurrent_edits_real_trees() {
    let mut world = setup_world();
    let registry = setup_registry();

    let node_a = spawn_3d(&mut world);
    world.add_component(node_a, LocalTransform3D::default());
    world.add_component(
        node_a,
        Health {
            hp: 100,
            max_hp: 100,
        },
    );

    let node_b = spawn_3d(&mut world);
    world.add_component(node_b, LocalTransform3D::default());
    world.add_component(node_b, Speed { value: 5.0 });
    world.set_parent(node_b, node_a);

    let node_file_id = Uuid::new_v4();
    let base_node_file = save_node(
        &world,
        &registry,
        node_file_id,
        "Merge Test",
        &[node_a, node_b],
    )
    .unwrap();
    let base_toml = to_toml_string(&base_node_file).unwrap();

    // Developer A edits node_a's health.
    world.get_component_mut::<Health>(node_a).unwrap().hp = 50;
    let ours_tree = save_node(
        &world,
        &registry,
        node_file_id,
        "Merge Test",
        &[node_a, node_b],
    )
    .unwrap();
    let ours_toml = to_toml_string(&ours_tree).unwrap();

    // Reset and simulate developer B editing node_b's speed.
    world.get_component_mut::<Health>(node_a).unwrap().hp = 100; // restore
    world.get_component_mut::<Speed>(node_b).unwrap().value = 10.0;
    let theirs_tree = save_node(
        &world,
        &registry,
        node_file_id,
        "Merge Test",
        &[node_a, node_b],
    )
    .unwrap();
    let theirs_toml = to_toml_string(&theirs_tree).unwrap();

    let result = three_way_merge(&base_toml, &ours_toml, &theirs_toml);
    match result {
        MergeResult::Clean(merged) => {
            // The merged result should contain A's health change AND B's speed change.
            assert!(
                merged.contains("50"),
                "merged should contain A's hp=50 change"
            );
            assert!(
                merged.contains("10"),
                "merged should contain B's speed=10 change"
            );

            // The merged output should be loadable.
            let mut verify_world = setup_world();
            let load_result = load_node(&mut verify_world, &registry, &merged);
            assert!(load_result.is_ok(), "merged TOML should be loadable");
        }
        MergeResult::Conflict(_) => {
            panic!("expected clean merge for edits to different nodes");
        }
    }
}
