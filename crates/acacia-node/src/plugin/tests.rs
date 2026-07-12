use super::*;
use crate::error::NodeError;
use crate::file::{
    component_storage_key, encode_component_payload, NodeData, NodeFile, NodeHeader,
};
use crate::operation::NodeLoadOpState;
use crate::registry::{NodeComponentDescriptor, NodeComponentRegistry};
use crate::save::{to_toml_string, write_node_file};
use acacia_api_desc::{FieldDescriptor, FieldType};
use acacia_app::App;
#[cfg(feature = "console")]
use acacia_console::{CommandRegistry, CommandResult};
use acacia_core::{AssetId, ComponentTypeId};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::tags::Layers;
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::World;
use acacia_loader::{AssetLoaderPlugin, AssetServer};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct CustomComponent {
    value: f32,
}

#[test]
fn node_plugin_full_round_trip() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);

    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<Children>("Children");

    {
        let registry = app.world.resource_mut::<NodeComponentRegistry>();
        registry.register_with_fields::<CustomComponent>(
            "CustomComponent",
            vec![FieldDescriptor::new("value", "Value", FieldType::F32)],
        );
    }
    app.world
        .register_component::<CustomComponent>("CustomComponent");

    let root = app.world.spawn();
    app.world.assign_id(root);
    app.world.add_component(root, NodeDimension::D3);
    app.world.add_component(
        root,
        LocalTransform3D {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    app.world
        .add_component(root, CustomComponent { value: 42.0 });

    let child = app.world.spawn();
    app.world.assign_id(child);
    app.world.add_component(child, NodeDimension::D3);
    app.world.add_component(
        child,
        LocalTransform3D {
            position: Vec3::new(4.0, 5.0, 6.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    app.world.set_parent(child, root);

    let node_file_id = Uuid::new_v4();
    let tree = save_world_node(&app.world, node_file_id, "Plugin Test", &[root, child]).unwrap();
    let toml_str = to_toml_string(&tree).unwrap();

    let mut app2 = App::new();
    app2.add_plugin(NodePlugin);
    app2.world.register_component::<Parent>("Parent");
    app2.world.register_component::<Children>("Children");
    {
        let registry = app2.world.resource_mut::<NodeComponentRegistry>();
        registry.register_with_fields::<CustomComponent>(
            "CustomComponent",
            vec![FieldDescriptor::new("value", "Value", FieldType::F32)],
        );
    }
    app2.world
        .register_component::<CustomComponent>("CustomComponent");

    let result = load_node_into_world(&mut app2.world, &toml_str).unwrap();

    assert_eq!(result.all_entities.len(), 2);
    assert_eq!(result.node_name, "Plugin Test");

    let root_uuid = app.world.get_entity_id(root).unwrap();
    let loaded_root = app2.world.lookup_by_id(root_uuid).unwrap();
    let custom = app2
        .world
        .get_component::<CustomComponent>(loaded_root)
        .unwrap();
    assert_eq!(custom.value, 42.0);
}

#[test]
fn node_plugin_registers_node_asset_loader() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);

    let id = acacia_core::AssetId::new();
    let node_file_id = Uuid::new_v4();
    let node_id = Uuid::new_v4();
    let toml = format!(
        r#"[node_file]
id = "{node_file_id}"
name = "Plugin Asset"
format_version = 1

[[node]]
id = "{node_id}"
name = "Root"
"#
    );

    let handle = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<crate::NodeAsset>(id, toml.as_bytes());

    assert_eq!(handle.state(), acacia_loader::HandleState::Loaded);
    assert_eq!(handle.get().unwrap().0.header.name, "Plugin Asset");
}

#[test]
fn loaded_node_registry_default() {
    let manager = LoadedNodeRegistry::new();
    assert!(manager.operations().is_empty());
    assert!(manager.loaded_nodes().is_empty());
}

#[test]
fn create_node_3d_has_3d_transforms_and_marker() {
    let mut world = World::new();
    let entity = create_node(&mut world, NodeDimension::D3);

    assert_eq!(node_dimension(&world, entity), Some(NodeDimension::D3));
    assert!(world.get_component::<NodeMarker>(entity).is_some());
    assert!(world.get_component::<LocalTransform3D>(entity).is_some());
    assert!(world.get_component::<GlobalTransform3D>(entity).is_some());
    assert!(world.get_component::<LocalTransform2D>(entity).is_none());
    assert!(world.get_component::<GlobalTransform2D>(entity).is_none());
    assert!(world.get_component::<Layers>(entity).is_some());
}

#[test]
fn create_node_2d_has_2d_transforms_and_marker() {
    let mut world = World::new();
    let entity = create_node(&mut world, NodeDimension::D2);

    assert_eq!(node_dimension(&world, entity), Some(NodeDimension::D2));
    assert!(world.get_component::<NodeMarker>(entity).is_some());
    assert!(world.get_component::<LocalTransform2D>(entity).is_some());
    assert!(world.get_component::<GlobalTransform2D>(entity).is_some());
    assert!(world.get_component::<LocalTransform3D>(entity).is_none());
    assert!(world.get_component::<GlobalTransform3D>(entity).is_none());
    assert!(world.get_component::<Layers>(entity).is_some());
}

#[test]
fn create_node_general_has_no_transforms_and_marker() {
    let mut world = World::new();
    let entity = create_node(&mut world, NodeDimension::General);

    assert_eq!(node_dimension(&world, entity), Some(NodeDimension::General));
    assert!(world.get_component::<NodeMarker>(entity).is_some());
    // A general node carries no transform component of any kind, forever.
    assert!(world.get_component::<LocalTransform3D>(entity).is_none());
    assert!(world.get_component::<GlobalTransform3D>(entity).is_none());
    assert!(world.get_component::<LocalTransform2D>(entity).is_none());
    assert!(world.get_component::<GlobalTransform2D>(entity).is_none());
    assert!(world.get_component::<Layers>(entity).is_some());
}

#[test]
fn node_dimension_code_round_trips() {
    for dimension in [NodeDimension::General, NodeDimension::D2, NodeDimension::D3] {
        assert_eq!(NodeDimension::from_u8(dimension.as_u8()), Some(dimension));
    }
    assert_eq!(NodeDimension::from_u8(3), None);
}

fn temp_node_path(name: &str) -> std::path::PathBuf {
    let mut path = std::env::temp_dir();
    path.push(format!(
        "acacia_node_test_{}_{}.acacia",
        name,
        Uuid::new_v4()
    ));
    path
}

fn minimal_node_file(name: &str) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: name.to_string(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Root".to_string(),
            order: 0,
            parent: None,
            dimension: Some(NodeDimension::D3.as_serialized_key().to_string()),
            transform_3d: Some(Default::default()),
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            refs: crate::file::SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    }
}

#[test]
fn load_node_async_returns_operation() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(NodePlugin);

    let path = temp_node_path("async_returns_operation");
    let tree = minimal_node_file("Async Test");
    write_node_file(&path, &tree).unwrap();

    let op = load_node_async(&mut app.world, path.to_str().unwrap());
    assert_eq!(op.state(), NodeLoadOpState::Loading);

    let manager = app.world.resource::<LoadedNodeRegistry>();
    assert_eq!(manager.operations().len(), 1);

    std::fs::remove_file(path).unwrap();
}

#[test]
fn node_load_operation_tick_advances_state() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(NodePlugin);

    let path = temp_node_path("async_tick_ready");
    let tree = minimal_node_file("Async Ready");
    write_node_file(&path, &tree).unwrap();

    let op = load_node_async(&mut app.world, path.to_str().unwrap());

    app.update();

    assert_eq!(op.state(), NodeLoadOpState::Ready);
    assert!(op.is_ready());

    std::fs::remove_file(path).unwrap();
}

#[test]
fn load_with_sources_maps_each_node_to_its_entity() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);

    let tree = minimal_node_file("Pickable");
    let root_id = tree.nodes[0].id;

    let result = load_node_file_into_world_with_sources(&mut app.world, &tree).unwrap();

    // The map the editor viewport uses to resolve a picked entity back to its
    // authoring node id must cover every spawned node.
    assert_eq!(result.source_entities.len(), tree.nodes.len());
    let entity = result.source_entities[&root_id];
    assert!(result.load.all_entities.contains(&entity));
}

#[test]
fn parsed_world_load_allows_multiple_roots_and_preserves_ids() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);

    let mut tree = minimal_node_file("Two Roots");
    tree.header.format_version = 1;
    tree.nodes[0].dimension = Some(NodeDimension::D3.as_serialized_key().to_string());
    let first_root_id = tree.nodes[0].id;
    let second_root_id = Uuid::new_v4();
    tree.nodes.push(NodeData {
        id: second_root_id,
        name: "RootB".to_string(),
        order: 1,
        parent: None,
        dimension: Some(NodeDimension::D3.as_serialized_key().to_string()),
        transform_3d: Some(Default::default()),
        transform_2d: None,
        components: toml::Table::new(),
        scripts: toml::Table::new(),
        refs: crate::file::SerializedReferenceTable::new(),
        instance: None,
        overrides: None,
    });

    let result = load_node_file_into_world_with_sources(&mut app.world, &tree).unwrap();

    assert_eq!(result.load.root_entities.len(), 2);
    assert_eq!(result.source_entities.len(), 2);
    assert!(app.world.lookup_by_id(first_root_id).is_some());
    assert!(app.world.lookup_by_id(second_root_id).is_some());
}

#[test]
fn save_world_node_allows_multiple_roots() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);

    let root_a = app.world.spawn();
    app.world.assign_id(root_a);
    app.world.add_component(root_a, NodeDimension::D3);
    app.world.add_component(root_a, LocalTransform3D::default());

    let root_b = app.world.spawn();
    app.world.assign_id(root_b);
    app.world.add_component(root_b, NodeDimension::D3);
    app.world.add_component(root_b, LocalTransform3D::default());

    let tree = save_world_node(
        &app.world,
        Uuid::new_v4(),
        "Two Root World",
        &[root_a, root_b],
    )
    .unwrap();

    assert_eq!(
        tree.nodes
            .iter()
            .filter(|node| node.parent.is_none())
            .count(),
        2
    );
}

#[test]
fn node_asset_refs_are_collected_from_stable_component_fields() {
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<CustomComponent>(
        "CustomAssetComponent",
        vec![FieldDescriptor::new(
            "asset",
            "Asset",
            FieldType::AssetRef { asset_type: None },
        )],
    );

    let descriptor = registry.get_by_name("CustomAssetComponent").unwrap();
    let asset = AssetId::new();
    let mut fields = toml::Table::new();
    fields.insert("asset".to_string(), toml::Value::String(asset.to_string()));
    let payload =
        encode_component_payload(&descriptor.component_descriptor, toml::Value::Table(fields))
            .unwrap();

    let mut source = minimal_node_file("Asset Refs");
    let mut node = source.nodes.remove(0);
    node.components
        .insert(component_storage_key(descriptor.descriptor.id), payload);
    let node_file = NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "Asset Refs".to_string(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes: vec![node],
    };

    let refs = collect_node_asset_refs(&registry, &node_file).unwrap();
    assert_eq!(refs, vec![asset]);
}

#[test]
fn node_asset_refs_can_use_component_owned_collector() {
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<CustomComponent>("CustomCollectorComponent", Vec::new());

    let asset = AssetId::new();
    let mut descriptor = registry
        .get_by_name("CustomCollectorComponent")
        .unwrap()
        .component_descriptor
        .clone();
    descriptor.display_name = "CustomCollectorComponent".to_string();

    let serialize_fn: crate::registry::SerializeFn =
        Arc::new(|_world, _entity| Some(toml::Value::Table(toml::Table::new())));
    let deserialize_fn: crate::registry::DeserializeFn = Arc::new(|_world, _entity, _value| Ok(()));
    let collected_asset = asset;
    registry.register_custom(
        NodeComponentDescriptor::with_component_descriptor(
            "CustomCollectorComponent",
            descriptor,
            ComponentTypeId::of::<CustomComponent>(),
            serialize_fn,
            deserialize_fn,
            None,
            Vec::new(),
        )
        .with_asset_dependency_collector(Arc::new(move |_| Ok(vec![collected_asset]))),
    );

    let descriptor = registry.get_by_name("CustomCollectorComponent").unwrap();
    let payload = encode_component_payload(
        &descriptor.component_descriptor,
        toml::Value::Table(Default::default()),
    )
    .unwrap();

    let mut source = minimal_node_file("Custom Asset Refs");
    let mut node = source.nodes.remove(0);
    node.components
        .insert(component_storage_key(descriptor.descriptor.id), payload);
    let node_file = NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "Custom Asset Refs".to_string(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes: vec![node],
    };

    let refs = collect_node_asset_refs(&registry, &node_file).unwrap();
    assert_eq!(refs, vec![asset]);
}

#[test]
fn load_node_async_missing_node_file_fails_operation() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(NodePlugin);

    let path = temp_node_path("missing");
    let op = load_node_async(&mut app.world, path.to_str().unwrap());

    assert_eq!(op.state(), NodeLoadOpState::Failed);
}

#[cfg(feature = "console")]
#[test]
fn node_load_console_command_loads_node_immediately() {
    let path = temp_node_path("console_load");
    let tree = minimal_node_file("Console Load");
    write_node_file(&path, &tree).unwrap();

    let mut registry = CommandRegistry::new();
    register_node_console_commands(&mut registry);

    let mut world = World::new();
    let result =
        registry.execute_with_world(&format!("node.load {}", path.display()), Some(&mut world));

    match result {
        CommandResult::Ok(Some(text)) => {
            assert!(text.contains("Loaded node 'Console Load'"));
            assert_eq!(world.alive_count(), 1);
            assert_eq!(
                world.resource::<LoadedNodeRegistry>().loaded_nodes().len(),
                1
            );
        }
        other => panic!("expected successful node.load, got {other:?}"),
    }

    std::fs::remove_file(path).unwrap();
}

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
format_version = 1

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
format_version = 1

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
format_version = 1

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
format_version = 1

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
format_version = 1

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
format_version = 1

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
format_version = 1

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
format_version = 1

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

#[test]
fn plugin_concerns_are_split_into_focused_submodules() {
    let root_src = include_str!("../plugin.rs");
    let registry_src = include_str!("registry.rs");
    let runtime_src = include_str!("runtime.rs");
    let lifecycle_src = include_str!("lifecycle.rs");
    let descriptors_src = include_str!("descriptors.rs");
    let console_src = include_str!("console.rs");
    let world_io_src = include_str!("world_io.rs");

    // The thin parent must load every concern through a focused submodule.
    for (path, module) in [
        ("plugin/registry.rs", "registry"),
        ("plugin/runtime.rs", "runtime"),
        ("plugin/lifecycle.rs", "lifecycle"),
        ("plugin/descriptors.rs", "descriptors"),
        ("plugin/console.rs", "console"),
        ("plugin/world_io.rs", "world_io"),
    ] {
        let declaration = format!("#[path = \"{path}\"]\nmod {module};");
        assert!(
            root_src.contains(&declaration),
            "plugin root must load the {module} concern through a focused module"
        );
    }
    assert!(
        root_src.contains("#[path = \"plugin/tests.rs\"]\nmod tests;"),
        "plugin root must load its tests through a focused module"
    );

    // The runtime marker/registry data types belong to the registry submodule.
    for name in [
        "pub struct NodeMarker",
        "pub enum NodeDimension",
        "pub struct LoadedNodeOwner",
        "pub struct LoadedNode",
        "pub struct LoadedNodeRegistry",
    ] {
        assert!(
            !root_src.contains(name),
            "plugin root must not own registry data type `{name}`"
        );
        assert!(
            registry_src.contains(name),
            "registry module must own `{name}`"
        );
    }

    // Async load/unload orchestration and the tick systems belong to lifecycle.
    for name in [
        "fn node_load_operation_tick_system(",
        "fn loaded_node_system(",
        "fn collect_node_asset_refs(",
        "fn load_node_async(",
        "fn unload_node(",
    ] {
        assert!(
            !root_src.contains(name),
            "plugin root must not own lifecycle function `{name}`"
        );
        assert!(
            lifecycle_src.contains(name),
            "lifecycle module must own `{name}`"
        );
    }

    // Hand-written built-in descriptor registration belongs to descriptors.
    for name in [
        "fn register_layers_node_descriptor(",
        "fn register_disabled_node_descriptor(",
    ] {
        assert!(
            !root_src.contains(name),
            "plugin root must not own descriptor helper `{name}`"
        );
        assert!(
            descriptors_src.contains(name),
            "descriptors module must own `{name}`"
        );
    }

    // Console command wiring belongs to the console submodule.
    for name in [
        "fn register_node_console_commands(",
        "fn load_node_file_from_console(",
    ] {
        assert!(
            !root_src.contains(name),
            "plugin root must not own console helper `{name}`"
        );
        assert!(
            console_src.contains(name),
            "console module must own `{name}`"
        );
    }

    // World save/load facade functions belong to world_io.
    for name in [
        "fn save_world_node(",
        "fn load_node_into_world(",
        "fn load_node_file_into_world(",
        "fn load_node_file_into_world_with_sources(",
    ] {
        assert!(
            !root_src.contains(name),
            "plugin root must not own world_io facade `{name}`"
        );
        assert!(
            world_io_src.contains(name),
            "world_io module must own `{name}`"
        );
    }

    // Runtime setup and node-entity markers belong to the runtime submodule.
    for name in [
        "fn ensure_node_runtime(",
        "fn create_node(",
        "fn register_node_runtime_components(",
        "fn validate_dimension_edge_kinds(",
    ] {
        assert!(
            !root_src.contains(name),
            "plugin root must not own runtime helper `{name}`"
        );
        assert!(
            runtime_src.contains(name),
            "runtime module must own `{name}`"
        );
    }

    // The Plugin wiring stays in the thin parent.
    assert!(
        root_src.contains("impl Plugin for NodePlugin"),
        "plugin root must keep the Plugin impl"
    );
}
