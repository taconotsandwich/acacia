#[cfg(all(feature = "scripting", feature = "dimension-3d"))]
#[test]
fn load_node_with_resolver_accepts_native_scripted_instances_without_field_map() {
    use acacia_script_fields::PendingScriptFields;

    let mut world = setup_world();
    PendingScriptFields::register(&mut world);
    NodeInstance::register(&mut world);
    NodeInstanceSource::register(&mut world);
    let mut reference_fields = acacia_script_fields::ScriptReferenceFieldRegistry::new();
    reference_fields
        .register_script("game::Enemy", Vec::new())
        .unwrap();
    world.insert_resource(reference_fields);
    let registry = setup_registry();

    // Prototype carries a native (Rust) `<crate>::<Type>` script; no field map
    // exists (C#-free project).
    let mut source_scripts = acacia_binary::Table::new();
    source_scripts.insert(
        "game::Enemy".into(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([
            ("speed".into(), acacia_binary::Value::Integer(5)),
            ("health".into(), acacia_binary::Value::Integer(100)),
        ])),
    );
    let source = NodeFile {
        header: crate::file::NodeHeader {
            id: Uuid::from_u128(0x710),
            name: "scripted".into(),
            format_version: crate::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::from_u128(0x711),
            name: "Scripted".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            #[cfg(feature = "dimension-3d")]
            transform_3d: Some(TransformData3D::default()),
            #[cfg(feature = "dimension-2d")]
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: source_scripts,
            refs: crate::file::SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    };

    let instance_id = Uuid::from_u128(0x713);
    let world_toml = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000712"
name = "world"
format_version = {NODE_FORMAT}

[[node]]
id = "{instance_id}"
name = "Instance"
dimension = "3d"
instance = "node_asset://scripted"

[node.transform_3d]
position = [0.0, 0.0, 0.0]

[node.overrides]
schema = {OVERRIDE_SCHEMA}

[node.overrides.scripts."game::Enemy"]
speed = 9
"#
    );

    let result = load_node_with_resolver(
        &mut world,
        &registry,
        &world_toml,
        &mut StaticResolver(source),
    )
    .expect("native-only scripted instance must load without a field map");
    let entity = world
        .lookup_by_id(instance_id)
        .expect("instance root spawned");
    assert!(result.all_entities.contains(&entity));

    // The native script was staged with the instance's override merged in.
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("native script staged as PendingScriptFields");
    let blob = pending
        .scripts
        .get("game::Enemy")
        .expect("native script name preserved");
    // Native fields stage as an AVAL table (never TOML text): the payload decodes
    // through the value codec, and the same bytes are not parseable as TOML.
    let fields = acacia_binary::binary_value::decode_table(blob)
        .expect("native fields must be a valid AVAL table payload, not TOML text");
    assert_eq!(
        fields.get("speed").and_then(acacia_binary::Value::as_integer),
        Some(9),
        "override applied: {fields:?}"
    );
    assert_eq!(
        fields.get("health").and_then(acacia_binary::Value::as_integer),
        Some(100),
        "prototype field kept: {fields:?}"
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn fully_qualified_descriptor_key_loads_without_short_alias_fallback() {
    let mut registry = NodeComponentRegistry::new();
    let descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.node.Speed").expect("valid descriptor key"),
        "Speed",
        "Speed",
        ComponentCategory::Custom("node".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    registry.register_with_component_descriptor::<Speed>("Speed", descriptor);
    let mut world = setup_world();
    let toml_str = &*format!(r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Descriptor Key"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."acacia.node.Speed"]
value = 2.5
"#);

    let result = load_node(&mut world, &registry, toml_str).expect("descriptor key loads");
    let entity = result.all_entities[0];
    assert_eq!(
        *world.get_component::<Speed>(entity).expect("Speed loaded"),
        Speed { value: 2.5 },
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn unregistered_short_component_alias_is_rejected() {
    let registry = setup_registry();
    let mut world = setup_world();
    let toml_str = &*format!(r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Alias Rejection"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.SpeedAlias]
value = 2.5
"#);

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::UnknownComponent(component)) if component == "SpeedAlias"
    ));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn ten_entity_integration() {
    let mut world = setup_world();
    let registry = setup_registry();

    // Create 10 entities with 3-deep hierarchy.
    let root1 = world.spawn();
    world.assign_id(root1);
    world.add_component(
        root1,
        LocalTransform3D {
            position: Vec3::new(1.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        root1,
        Health {
            hp: 100,
            max_hp: 100,
        },
    );

    let root2 = world.spawn();
    world.assign_id(root2);
    world.add_component(root2, LocalTransform3D::default());
    world.set_parent(root2, root1);

    let mut entities = vec![root1, root2];

    // 4 children of root1
    for i in 0..4 {
        let child = world.spawn();
        world.assign_id(child);
        world.add_component(
            child,
            LocalTransform3D {
                position: Vec3::new(0.0, i as f32, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(
            child,
            Speed {
                value: i as f32 * 2.0,
            },
        );
        world.set_parent(child, root1);
        entities.push(child);
    }

    // 2 children of root2
    for i in 0..2 {
        let child = world.spawn();
        world.assign_id(child);
        world.add_component(
            child,
            LocalTransform3D {
                position: Vec3::new(0.0, 0.0, i as f32),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.set_parent(child, root2);
        entities.push(child);
    }

    // 2 grandchildren of the first child of root1
    let first_child = entities[2];
    for i in 0..2 {
        let grandchild = world.spawn();
        world.assign_id(grandchild);
        world.add_component(
            grandchild,
            LocalTransform3D {
                position: Vec3::new(i as f32, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(grandchild, Health { hp: 50, max_hp: 50 });
        world.set_parent(grandchild, first_child);
        entities.push(grandchild);
    }

    assert_eq!(entities.len(), 10);

    // Save reads the authoritative dimension marker; these are all 3D nodes.
    for &entity in &entities {
        world.add_component(entity, NodeDimension::D3);
    }

    // Save
    let node_file_id = Uuid::new_v4();
    let tree = save_node(&world, &registry, node_file_id, "Integration", &entities).unwrap();
    let toml_str = to_toml_string(&tree).unwrap();

    // Load into fresh world
    let mut world2 = setup_world();
    let result = load_node(&mut world2, &registry, &toml_str).unwrap();

    assert_eq!(result.all_entities.len(), 10);
    assert_eq!(result.node_name, "Integration");

    // Verify every entity's UUID matches
    for &entity in &entities {
        let uuid = world.get_entity_id(entity).unwrap();
        let loaded_entity = world2.lookup_by_id(uuid).unwrap();
        assert!(world2.is_alive(loaded_entity));

        // Verify transforms match
        let orig_lt = world.get_component::<LocalTransform3D>(entity).unwrap();
        let loaded_lt = world2
            .get_component::<LocalTransform3D>(loaded_entity)
            .unwrap();
        assert_eq!(orig_lt.position, loaded_lt.position);
        assert_eq!(orig_lt.scale, loaded_lt.scale);
    }

    // Verify components round-tripped
    let root1_uuid = world.get_entity_id(root1).unwrap();
    let loaded_root1 = world2.lookup_by_id(root1_uuid).unwrap();
    let health = world2.get_component::<Health>(loaded_root1).unwrap();
    assert_eq!(
        *health,
        Health {
            hp: 100,
            max_hp: 100
        }
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn round_trip_identity() {
    let mut world1 = setup_world();
    let registry = setup_registry();

    let root = world1.spawn();
    world1.assign_id(root);
    world1.add_component(root, NodeDimension::D3);
    world1.add_component(
        root,
        LocalTransform3D {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world1.add_component(
        root,
        Health {
            hp: 42,
            max_hp: 100,
        },
    );

    let child = world1.spawn();
    world1.assign_id(child);
    world1.add_component(child, NodeDimension::D3);
    world1.add_component(
        child,
        LocalTransform3D {
            position: Vec3::new(4.0, 5.0, 6.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world1.add_component(child, Speed { value: 3.5 });
    world1.set_parent(child, root);

    let node_file_id = Uuid::new_v4();
    let tree1 = save_node(
        &world1,
        &registry,
        node_file_id,
        "RoundTrip",
        &[root, child],
    )
    .unwrap();
    let toml1 = to_toml_string(&tree1).unwrap();

    // Load into world2
    let mut world2 = setup_world();
    let result = load_node(&mut world2, &registry, &toml1).unwrap();

    // Save world2
    let tree2 = save_node(
        &world2,
        &registry,
        node_file_id,
        "RoundTrip",
        &result.all_entities,
    )
    .unwrap();
    let toml2 = to_toml_string(&tree2).unwrap();

    assert_eq!(toml1, toml2);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn missing_parent_errors_without_spawning() {
    let registry = setup_registry();
    let missing_parent = "00000000-0000-0000-0000-fffffffffff0";
    let toml_str = &*format!(r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Missing Parent Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Orphan"
order = 0
dimension = "3d"
parent = "00000000-0000-0000-0000-fffffffffff0"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#);

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str);

    assert!(matches!(
        result,
        Err(NodeError::MissingParent(parent)) if parent.to_string() == missing_parent
    ));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn non_finite_transform_errors_without_spawning() {
    let registry = setup_registry();
    let toml_str = &*format!(r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Invalid Transform Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "BadTransform"
order = 0
dimension = "3d"

[node.transform_3d]
position = [nan, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#);

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str);

    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, message })
            if component == "LocalTransform3D" && message.contains("position[0]")
    ));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn zero_length_rotation_errors_without_spawning() {
    let registry = setup_registry();
    let toml_str = &*format!(r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Invalid Rotation Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "BadRotation"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 0.0]
scale = [1.0, 1.0, 1.0]
"#);

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str);

    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, message })
            if component == "LocalTransform3D" && message.contains("non-zero length")
    ));
    assert_eq!(world.alive_count(), 0);
}
