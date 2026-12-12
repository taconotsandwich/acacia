#[cfg(feature = "dimension-3d")]
#[test]
fn additive_load_two_nodes() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");

    let mut registry = NodeComponentRegistry::new();
    registry.register_runtime::<LocalTransform3D>("LocalTransform3D");
    world.insert_resource(registry);
    world.insert_resource(LoadedNodeRegistry::new());

    let tree1_id = Uuid::new_v4();
    let tree1_toml = format!(
        r#"[node_file]
id = "{tree1_id}"
name = "Tree1"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000001"
name = "Node1"
order = 0
dimension = "3d"

[node.transform_3d]
position = [1.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result1 = load_node_into_world(&mut world, &tree1_toml).unwrap();
    for &entity in &result1.all_entities {
        world.add_component(entity, LoadedNodeOwner(result1.node_id));
    }

    let mut manager = world.remove_resource::<LoadedNodeRegistry>().unwrap();
    manager.register_node(LoadedNode {
        node_id: result1.node_id,
        name: result1.node_name.clone(),
        path: "tree1.acacia".to_string(),
        root_entities: result1.root_entities.clone(),
    });
    world.insert_resource(manager);

    let tree2_id = Uuid::new_v4();
    let tree2_toml = format!(
        r#"[node_file]
id = "{tree2_id}"
name = "Tree2"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000002"
name = "Node2"
order = 0
dimension = "3d"

[node.transform_3d]
position = [2.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result2 = load_node_into_world(&mut world, &tree2_toml).unwrap();
    for &entity in &result2.all_entities {
        world.add_component(entity, LoadedNodeOwner(result2.node_id));
    }

    let mut manager = world.remove_resource::<LoadedNodeRegistry>().unwrap();
    manager.register_node(LoadedNode {
        node_id: result2.node_id,
        name: result2.node_name.clone(),
        path: "tree2.acacia".to_string(),
        root_entities: result2.root_entities.clone(),
    });
    world.insert_resource(manager);

    // Both node_files are loaded.
    let manager = world.resource::<LoadedNodeRegistry>();
    assert_eq!(manager.loaded_nodes().len(), 2);
    assert!(manager.is_loaded(tree1_id));
    assert!(manager.is_loaded(tree2_id));

    // Both entities exist with correct owners.
    let e1 = result1.all_entities[0];
    let e2 = result2.all_entities[0];
    assert_eq!(
        world.get_component::<LoadedNodeOwner>(e1).unwrap().0,
        tree1_id
    );
    assert_eq!(
        world.get_component::<LoadedNodeOwner>(e2).unwrap().0,
        tree2_id
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn unload_despawns_only_owned_entities() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");

    let mut registry = NodeComponentRegistry::new();
    registry.register_runtime::<LocalTransform3D>("LocalTransform3D");
    world.insert_resource(registry);
    world.insert_resource(LoadedNodeRegistry::new());

    let tree1_id = Uuid::new_v4();
    let tree1_toml = format!(
        r#"[node_file]
id = "{tree1_id}"
name = "Tree1"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "TreeOneNode"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result1 = load_node_into_world(&mut world, &tree1_toml).unwrap();
    for &entity in &result1.all_entities {
        world.add_component(entity, LoadedNodeOwner(result1.node_id));
    }

    let mut manager = world.remove_resource::<LoadedNodeRegistry>().unwrap();
    manager.register_node(LoadedNode {
        node_id: result1.node_id,
        name: result1.node_name.clone(),
        path: "tree1.acacia".to_string(),
        root_entities: result1.root_entities.clone(),
    });
    world.insert_resource(manager);

    let tree2_id = Uuid::new_v4();
    let tree2_toml = format!(
        r#"[node_file]
id = "{tree2_id}"
name = "Tree2"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000020"
name = "TreeTwoNode"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result2 = load_node_into_world(&mut world, &tree2_toml).unwrap();
    for &entity in &result2.all_entities {
        world.add_component(entity, LoadedNodeOwner(result2.node_id));
    }

    let mut manager = world.remove_resource::<LoadedNodeRegistry>().unwrap();
    manager.register_node(LoadedNode {
        node_id: result2.node_id,
        name: result2.node_name.clone(),
        path: "tree2.acacia".to_string(),
        root_entities: result2.root_entities.clone(),
    });
    world.insert_resource(manager);

    let e1 = result1.all_entities[0];
    let e2 = result2.all_entities[0];
    assert!(world.is_alive(e1));
    assert!(world.is_alive(e2));

    // Unload tree 1.
    unload_node(&mut world, tree1_id);
    loaded_node_system(&mut world);

    // Tree 1 entity despawned, tree 2 survives.
    assert!(!world.is_alive(e1));
    assert!(world.is_alive(e2));

    let manager = world.resource::<LoadedNodeRegistry>();
    assert!(!manager.is_loaded(tree1_id));
    assert!(manager.is_loaded(tree2_id));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn entity_without_owner_survives_unload() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");

    let mut registry = NodeComponentRegistry::new();
    registry.register_runtime::<LocalTransform3D>("LocalTransform3D");
    world.insert_resource(registry);
    world.insert_resource(LoadedNodeRegistry::new());

    // Spawn a persistent entity (no LoadedNodeOwner).
    let persistent = world.spawn();
    world.assign_id(persistent);
    world.add_component(persistent, LocalTransform3D::default());

    let node_file_id = Uuid::new_v4();
    let tree_toml = format!(
        r#"[node_file]
id = "{node_file_id}"
name = "Tree"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000030"
name = "Owned"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result = load_node_into_world(&mut world, &tree_toml).unwrap();
    for &entity in &result.all_entities {
        world.add_component(entity, LoadedNodeOwner(result.node_id));
    }

    let mut manager = world.remove_resource::<LoadedNodeRegistry>().unwrap();
    manager.register_node(LoadedNode {
        node_id: result.node_id,
        name: result.node_name.clone(),
        path: "tree.acacia".to_string(),
        root_entities: result.root_entities.clone(),
    });
    world.insert_resource(manager);

    let owned = result.all_entities[0];
    assert!(world.is_alive(persistent));
    assert!(world.is_alive(owned));

    unload_node(&mut world, node_file_id);
    loaded_node_system(&mut world);

    assert!(world.is_alive(persistent));
    assert!(!world.is_alive(owned));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn removing_owner_makes_entity_persistent() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");

    let mut registry = NodeComponentRegistry::new();
    registry.register_runtime::<LocalTransform3D>("LocalTransform3D");
    world.insert_resource(registry);
    world.insert_resource(LoadedNodeRegistry::new());

    let node_file_id = Uuid::new_v4();
    let tree_toml = format!(
        r#"[node_file]
id = "{node_file_id}"
name = "Tree"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000040"
name = "WillBePersistent"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result = load_node_into_world(&mut world, &tree_toml).unwrap();
    for &entity in &result.all_entities {
        world.add_component(entity, LoadedNodeOwner(result.node_id));
    }

    let mut manager = world.remove_resource::<LoadedNodeRegistry>().unwrap();
    manager.register_node(LoadedNode {
        node_id: result.node_id,
        name: result.node_name.clone(),
        path: "tree.acacia".to_string(),
        root_entities: result.root_entities.clone(),
    });
    world.insert_resource(manager);

    let entity = result.all_entities[0];

    // Remove the owner to make entity persistent.
    world.remove_component::<LoadedNodeOwner>(entity);

    unload_node(&mut world, node_file_id);
    loaded_node_system(&mut world);

    // Entity survives because it no longer has LoadedNodeOwner.
    assert!(world.is_alive(entity));
}

#[test]
fn duplicate_node_id_error() {
    let manager = LoadedNodeRegistry::new();
    let node_file_id = Uuid::new_v4();

    let mut manager = manager;
    manager.register_node(LoadedNode {
        node_id: node_file_id,
        name: "First".to_string(),
        path: "first.acacia".to_string(),
        root_entities: vec![],
    });

    assert!(manager.is_loaded(node_file_id));

    // Verifying the error variant exists and formats correctly.
    let err = NodeError::DuplicateNodeId(node_file_id);
    assert!(err.to_string().contains(&node_file_id.to_string()));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn uuid_collision_across_nodes() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");

    let mut registry = NodeComponentRegistry::new();
    registry.register_runtime::<LocalTransform3D>("LocalTransform3D");
    world.insert_resource(registry);

    let shared_entity_uuid = "00000000-0000-0000-0000-000000000099";

    let tree1_toml = format!(
        r#"[node_file]
id = "{}"
name = "Tree1"
format_version = {NODE_FORMAT}

[[node]]
id = "{shared_entity_uuid}"
name = "Node"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#,
        Uuid::new_v4()
    );

    let tree2_toml = format!(
        r#"[node_file]
id = "{}"
name = "Tree2"
format_version = {NODE_FORMAT}

[[node]]
id = "{shared_entity_uuid}"
name = "SameUuid"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#,
        Uuid::new_v4()
    );

    // Load tree 1 -- should succeed.
    let result1 = load_node_into_world(&mut world, &tree1_toml);
    assert!(result1.is_ok());

    // Load tree 2 with same entity UUID -- should fail.
    let result2 = load_node_into_world(&mut world, &tree2_toml);
    assert!(result2.is_err());
    assert!(matches!(result2.unwrap_err(), NodeError::DuplicateUuid(_)));
}

#[test]
fn register_and_remove_node() {
    let mut manager = LoadedNodeRegistry::new();
    let id = Uuid::new_v4();

    manager.register_node(LoadedNode {
        node_id: id,
        name: "Test".to_string(),
        path: "test.acacia".to_string(),
        root_entities: vec![],
    });

    assert!(manager.is_loaded(id));
    assert_eq!(manager.get_node(id).unwrap().name, "Test");

    let removed = manager.remove_node(id);
    assert!(removed.is_some());
    assert!(!manager.is_loaded(id));
}
