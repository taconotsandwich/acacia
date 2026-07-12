use super::*;
use crate::registry::NodeComponentRegistry;
use crate::save::{save_node, to_toml_string};
use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
    FieldDescriptor, FieldType,
};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::World;
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Health {
    hp: u32,
    max_hp: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Speed {
    value: f32,
}

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<NodeDimension>("NodeDimension");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<Health>("Health");
    world.register_component::<Speed>("Speed");
    world
}

fn setup_registry() -> NodeComponentRegistry {
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<Health>(
        "Health",
        vec![
            FieldDescriptor::new("hp", "HP", FieldType::U32),
            FieldDescriptor::new("max_hp", "Max HP", FieldType::U32),
        ],
    );
    registry.register_with_fields::<Speed>(
        "Speed",
        vec![FieldDescriptor::new("value", "Value", FieldType::F32)],
    );
    registry
}

#[cfg(feature = "scripting")]
fn renamed_script_field_map() -> acacia_scripting_core::field_map::FieldMapResource {
    use acacia_scripting_core::field_map::{FieldBlobEntry, FieldMapResource};

    const CURRENT_NAME: &str = "Game.Current";
    const LEGACY_NAME: &str = "Game.Legacy";
    let current_id = xxhash_rust::xxh64::xxh64(CURRENT_NAME.as_bytes(), 0);
    let legacy_id = xxhash_rust::xxh64::xxh64(LEGACY_NAME.as_bytes(), 0);
    let mut field_map = FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: current_id,
        type_aliases: vec![legacy_id],
        blob_size: 0,
        blob_alignment: 1,
        fields: vec![],
        dynamic_fields: vec![],
        default_blob: vec![],
        dynamic_defaults: vec![],
    }]);
    field_map.register_name(CURRENT_NAME.to_owned(), current_id);
    field_map
}

#[cfg(feature = "scripting")]
#[test]
fn load_canonicalizes_historical_script_type_name_before_staging_pending_fields() {
    const CURRENT_NAME: &str = "Game.Current";
    const LEGACY_NAME: &str = "Game.Legacy";
    let mut world = setup_world();
    world.insert_resource(renamed_script_field_map());

    let result = load_node(
        &mut world,
        &setup_registry(),
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Renamed Script"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "general"

[node.scripts."Game.Legacy"]
Value = 7
"#,
    )
    .unwrap();

    let pending = world
        .get_component::<acacia_scripting_core::PendingScriptFields>(result.all_entities[0])
        .expect("renamed script must be staged");
    assert!(pending.scripts.contains_key(CURRENT_NAME));
    assert!(!pending.scripts.contains_key(LEGACY_NAME));
    assert_eq!(
        std::str::from_utf8(&pending.scripts[CURRENT_NAME]).unwrap(),
        "Value = 7\n"
    );
}

#[cfg(feature = "scripting")]
#[test]
fn load_rejects_canonical_and_historical_names_for_the_same_script() {
    let mut world = setup_world();
    world.insert_resource(renamed_script_field_map());

    let error = load_node(
        &mut world,
        &setup_registry(),
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Renamed Script Collision"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "general"

[node.scripts."Game.Current"]
Value = 1

[node.scripts."Game.Legacy"]
Value = 2
"#,
    )
    .unwrap_err();

    assert!(matches!(error, NodeError::ScriptFieldAlias { .. }));
    assert!(error.to_string().contains("canonical and historical names"));
    assert!(
        world.lookup_by_id(Uuid::from_u128(0x10)).is_none(),
        "name collision must fail before spawning the authored node"
    );
}

struct StaticResolver(NodeFile);
impl crate::node_instance::NodeInstanceResolver for StaticResolver {
    fn resolve(&mut self, _source_path: &str) -> Result<NodeFile, NodeError> {
        Ok(self.0.clone())
    }
}

fn health_component(hp: i64, max_hp: i64) -> toml::Value {
    let mut health = toml::Table::new();
    health.insert("hp".to_string(), toml::Value::Integer(hp));
    health.insert("max_hp".to_string(), toml::Value::Integer(max_hp));
    let mut comps = toml::Table::new();
    comps.insert("Health".to_string(), toml::Value::Table(health));
    toml::Value::Table(comps)
}

#[test]
fn load_node_with_resolver_expands_instance_and_applies_override() {
    let mut world = setup_world();
    world.register_component::<NodeInstance>("NodeInstance");
    world.register_component::<NodeInstanceSource>("NodeInstanceSource");
    let registry = setup_registry();

    // NodeAsset: one root "Grunt" with Health { hp = 10, max_hp = 100 }.
    let node_asset = NodeFile {
        header: crate::file::NodeHeader {
            id: Uuid::from_u128(0x500),
            name: "enemy".to_string(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::from_u128(0x501),
            name: "Grunt".to_string(),
            order: 0,
            parent: None,
            dimension: Some("3d".to_string()),
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components: health_component(10, 100).as_table().cloned().unwrap(),
            scripts: toml::Table::new(),
            instance: None,
            overrides: None,
        }],
    };

    let instance_id = Uuid::from_u128(0xF00);
    let world_toml = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "world"
format_version = 1

[[node]]
id = "{instance_id}"
name = "EnemyInstance"
dimension = "3d"
instance = "node_asset://enemy"

[node.transform_3d]
position = [10.0, 0.0, -5.0]

[node.overrides.components.Health]
max_hp = 50
"#
    );

    let mut resolver = StaticResolver(node_asset);
    let result =
        load_node_with_resolver(&mut world, &registry, &world_toml, &mut resolver).unwrap();
    assert_eq!(result.all_entities.len(), 1);

    let entity = world
        .lookup_by_id(instance_id)
        .expect("instance root spawned");
    let health = world
        .get_component::<Health>(entity)
        .expect("Health merged");
    assert_eq!(health.max_hp, 50, "override applied");
    assert_eq!(health.hp, 10, "node_asset baseline preserved");

    let instance = world
        .get_component::<NodeInstance>(entity)
        .expect("NodeInstance on root");
    assert_eq!(instance.source_path, "node_asset://enemy");

    let source = world
        .get_component::<NodeInstanceSource>(entity)
        .expect("NodeInstanceSource on member");
    assert_eq!(source.source_node, Uuid::from_u128(0x501));
    assert_eq!(source.instance_root, entity);

    // Placement transform comes from the instance node, not the node_asset.
    let local = world.get_component::<LocalTransform3D>(entity).unwrap();
    assert_eq!(local.position, Vec3::new(10.0, 0.0, -5.0));
}

#[cfg(feature = "scripting")]
#[test]
fn load_node_with_resolver_rejects_scripted_instances_without_field_map() {
    let mut world = setup_world();
    let registry = setup_registry();
    let mut source_scripts = toml::Table::new();
    source_scripts.insert(
        "Game.Script".into(),
        toml::Value::Table(toml::Table::from_iter([(
            "OldValue".into(),
            toml::Value::Integer(1),
        )])),
    );
    let source = NodeFile {
        header: crate::file::NodeHeader {
            id: Uuid::from_u128(0x700),
            name: "scripted".into(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::from_u128(0x701),
            name: "Scripted".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components: toml::Table::new(),
            scripts: source_scripts,
            instance: None,
            overrides: None,
        }],
    };
    let world_toml = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000702"
name = "world"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000703"
name = "Instance"
dimension = "3d"
instance = "node_asset://scripted"

[node.transform_3d]
position = [0.0, 0.0, 0.0]

[node.overrides.scripts."Game.Script"]
NewValue = 2
"#;

    let error = load_node_with_resolver(
        &mut world,
        &registry,
        world_toml,
        &mut StaticResolver(source),
    )
    .expect_err("scripted instance expansion without alias metadata must fail");
    assert!(matches!(error, NodeError::ScriptFieldMapRequired));
    assert!(
        world.lookup_by_id(Uuid::from_u128(0x703)).is_none(),
        "failure must be atomic"
    );
}

#[test]
fn fully_qualified_descriptor_key_loads_without_short_alias_fallback() {
    let mut registry = NodeComponentRegistry::new();
    let descriptor = ComponentDescriptor::new(
        DescriptorKey::new("acacia.node.Speed").expect("valid descriptor key"),
        "Speed",
        "Speed",
        ComponentCategory::Custom("node".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    registry.register_with_component_descriptor::<Speed>("Speed", descriptor);
    let mut world = setup_world();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Descriptor Key"
format_version = 1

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
"#;

    let result = load_node(&mut world, &registry, toml_str).expect("descriptor key loads");
    let entity = result.all_entities[0];
    assert_eq!(
        *world.get_component::<Speed>(entity).expect("Speed loaded"),
        Speed { value: 2.5 },
    );
}

#[test]
fn unregistered_short_component_alias_is_rejected() {
    let registry = setup_registry();
    let mut world = setup_world();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Alias Rejection"
format_version = 1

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
"#;

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::UnknownComponent(component)) if component == "SpeedAlias"
    ));
    assert_eq!(world.alive_count(), 0);
}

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

#[test]
fn missing_parent_errors_without_spawning() {
    let registry = setup_registry();
    let missing_parent = "00000000-0000-0000-0000-fffffffffff0";
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Missing Parent Test"
format_version = 1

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
"#;

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str);

    assert!(matches!(
        result,
        Err(NodeError::MissingParent(parent)) if parent.to_string() == missing_parent
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn non_finite_transform_errors_without_spawning() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Invalid Transform Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "BadTransform"
order = 0
dimension = "3d"

[node.transform_3d]
position = [nan, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str);

    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, message })
            if component == "LocalTransform3D" && message.contains("position[0]")
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn zero_length_rotation_errors_without_spawning() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Invalid Rotation Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "BadRotation"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 0.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str);

    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, message })
            if component == "LocalTransform3D" && message.contains("non-zero length")
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn non_unit_rotation_is_normalized_on_load() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Normalize Rotation Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "ScaledRotation"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 2.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str).unwrap();
    let entity = result.all_entities[0];
    let transform = world.get_component::<LocalTransform3D>(entity).unwrap();

    assert!((transform.rotation.length() - 1.0).abs() < 1e-6);
    assert!(transform.rotation.abs_diff_eq(Quat::IDENTITY, 1e-6));
}

#[test]
fn instantiate_node_asset_rejects_invalid_root_transform_override() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Root Override Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    let result = instantiate_node_asset(
        &mut world,
        &registry,
        toml_str,
        Some(LocalTransform3D {
            position: Vec3::new(f32::INFINITY, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }),
    );

    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, message })
            if component == "LocalTransform3D" && message.contains("root_transform.position[0]")
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn instantiate_node_asset_rejects_duplicate_source_uuids_without_spawning() {
    let registry = setup_registry();
    let duplicate_id = "00000000-0000-0000-0000-000000000010";
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Duplicate NodeAsset Node Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "RootA"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "RootB"
order = 1
dimension = "3d"

[node.transform_3d]
position = [1.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    let result = instantiate_node_asset(&mut world, &registry, toml_str, None);

    assert!(matches!(
        result,
        Err(NodeError::DuplicateUuid(id)) if id.to_string() == duplicate_id
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn instantiate_node_asset_rejects_multiple_roots_without_spawning() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Multi Root NodeAsset Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "RootA"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000011"
name = "RootB"
order = 1
dimension = "3d"

[node.transform_3d]
position = [1.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    let result = instantiate_node_asset(&mut world, &registry, toml_str, None);

    assert!(matches!(result, Err(NodeError::InvalidRootCount(2))));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn unknown_component_errors() {
    let registry = setup_registry();
    let unknown_id = "99999999-0000-0000-0000-000000000001";
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Unknown Component Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "TestNode"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."{unknown_id}"]

[node.components."{unknown_id}".fields]
"#
    );

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, &toml_str);

    assert!(matches!(
        result,
        Err(NodeError::UnknownComponent(component)) if component == unknown_id
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn invalid_node_name_errors_without_spawning() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Invalid Name Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "bad/name"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str);

    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, message })
            if component == "Name" && message.contains("reserved character")
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn malformed_descriptor_envelope_errors() {
    let registry = setup_registry();
    let descriptor_id = registry
        .get_by_name("Speed")
        .expect("Speed descriptor registered")
        .component_descriptor
        .id;
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Malformed Descriptor Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "TestNode"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."{descriptor_id}"]
fields = 1
"#
    );

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, &toml_str);

    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, .. }) if component == descriptor_id.to_string()
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn short_component_alias_is_rejected() {
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<Speed>(
        "SpriteRenderer2D",
        vec![FieldDescriptor::new("value", "Value", FieldType::F32)],
    );

    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Speed>("Speed");

    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Short Alias Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "TestNode"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.SpriteRenderer]
value = 3.5
"#;

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::UnknownComponent(component)) if component == "SpriteRenderer"
    ));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(feature = "scripting")]
#[test]
fn load_attaches_pending_script_fields() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Script Fields Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 1.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.EnemyAI]
Speed = 5.0
Target = [10.0, 0.0, 0.0]
"#;

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    let result = load_node(&mut world, &registry, toml_str).unwrap();

    let entity = result.all_entities[0];
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("entity must have PendingScriptFields");

    assert!(pending.scripts.contains_key("EnemyAI"));
    let enemy_blob = &pending.scripts["EnemyAI"];
    let enemy_toml = std::str::from_utf8(enemy_blob).unwrap();
    let parsed: toml::Table = toml::from_str(enemy_toml).unwrap();
    assert_eq!(parsed["Speed"], toml::Value::Float(5.0));
}

#[cfg(feature = "scripting")]
#[test]
fn load_skips_disabled_pending_script_fields() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Disabled Script Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 1.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.EnabledAI]
Speed = 5.0

[node.scripts.DisabledAI]
Speed = 7.0

[node.scripts.DisabledAI.__acacia]
enabled = false
"#;

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    let result = load_node(&mut world, &registry, toml_str).unwrap();

    let entity = result.all_entities[0];
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("enabled script should still create PendingScriptFields");

    assert!(pending.scripts.contains_key("EnabledAI"));
    assert!(!pending.scripts.contains_key("DisabledAI"));
    let enabled_toml = std::str::from_utf8(&pending.scripts["EnabledAI"]).unwrap();
    let parsed: toml::Table = toml::from_str(enabled_toml).unwrap();
    assert!(!parsed.contains_key(crate::file::SCRIPT_METADATA_TABLE));
}

#[cfg(feature = "scripting")]
#[test]
fn load_no_scripts_no_pending_component() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "No Scripts"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Plain"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    let result = load_node(&mut world, &registry, toml_str).unwrap();

    let entity = result.all_entities[0];
    assert!(
        world.get_component::<PendingScriptFields>(entity).is_none(),
        "entity without scripts must not have PendingScriptFields"
    );
}

#[cfg(feature = "scripting")]
#[test]
fn save_preserves_pending_script_fields() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Script Round Trip"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.EnemyAI]
Speed = 5.0
"#;

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    let result = load_node(&mut world, &registry, toml_str).unwrap();

    // Save back and verify scripts table is preserved.
    let tree = save_node(
        &world,
        &registry,
        result.node_id,
        &result.node_name,
        &result.all_entities,
    )
    .unwrap();

    assert!(
        !tree.nodes[0].scripts.is_empty(),
        "scripts table must be preserved"
    );
    assert!(tree.nodes[0].scripts.contains_key("EnemyAI"));

    let enemy = &tree.nodes[0].scripts["EnemyAI"];
    if let toml::Value::Table(t) = enemy {
        assert_eq!(t["Speed"], toml::Value::Float(5.0));
    } else {
        panic!("scripts.EnemyAI must be a table");
    }
}

/// Without the `scripting` feature there is no PendingScriptFields staging
/// component: a file carrying script tables still loads its nodes, transforms,
/// and components, the script tables are ignored, and a re-save emits an empty
/// `scripts` table.
#[cfg(not(feature = "scripting"))]
#[test]
fn scripting_off_round_trip_loads_nodes_and_drops_scripts() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Script Round Trip"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [1.0, 2.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.EnemyAI]
Speed = 5.0
"#;

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str).unwrap();
    assert_eq!(result.all_entities.len(), 1);

    let entity = result.all_entities[0];
    let transform = world
        .get_component::<LocalTransform3D>(entity)
        .expect("node with script tables must still load its transform");
    assert_eq!(transform.position, Vec3::new(1.0, 2.0, 3.0));

    let tree = save_node(
        &world,
        &registry,
        result.node_id,
        &result.node_name,
        &result.all_entities,
    )
    .unwrap();
    assert!(
        tree.nodes[0].scripts.is_empty(),
        "without the scripting feature the saved scripts table must be empty"
    );
}

/// Instantiating a node asset whose script holds a node-ref pointing at a
/// sibling node in the same asset must rewrite the stored authoring UUID to
/// the sibling's freshly-spawned NodeId, so the reference resolves inside the
/// new instance instead of dangling on the unused authoring UUID.
#[cfg(feature = "scripting")]
#[test]
fn instantiate_remaps_node_ref_to_freshly_spawned_sibling() {
    use acacia_scripting_core::field_map::{
        FieldBlobEntry, FieldEntry, FieldMapResource, FIELD_TAG_NODE_REF,
    };

    // The script type "RefHolder" has a single node-ref field "TargetNode"
    // occupying a 16-byte UUID slot (tag 18), mirroring the C# generator.
    let entry = FieldBlobEntry {
        type_id: 0xF00D_0001_u64, // arbitrary; only the name mapping is exercised here
        type_aliases: vec![],
        blob_size: 16,
        blob_alignment: 1,
        fields: vec![FieldEntry {
            type_tag: FIELD_TAG_NODE_REF,
            ecs_offset: 0,
            name: "TargetNode".to_owned(),
            aliases: vec![],
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 16],
        dynamic_defaults: Vec::new(),
    };
    let type_id = entry.type_id;
    let mut field_map = FieldMapResource::from_entries(vec![entry]);
    field_map.register_name("RefHolder".to_owned(), type_id);

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.insert_resource(field_map);
    let registry = setup_registry();

    // Two sibling nodes; the parent's RefHolder script references the child by
    // its AUTHORING NodeId. Both nodes get fresh NodeIds on instantiate.
    let parent_authoring = "00000000-0000-0000-0000-0000000000a0";
    let child_authoring = "00000000-0000-0000-0000-0000000000b0";
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Ref Remap Asset"
format_version = 1

[[node]]
id = "{parent_authoring}"
name = "Parent"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.RefHolder]
TargetNode = "{child_authoring}"

[[node]]
id = "{child_authoring}"
name = "Child"
order = 1
dimension = "3d"
parent = "{parent_authoring}"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result = instantiate_node_asset_with_sources(&mut world, &registry, &toml_str, None, None)
        .expect("instantiate must succeed");

    // The fresh NodeId the child was actually spawned with.
    let child_authoring_uuid = Uuid::parse_str(child_authoring).unwrap();
    let child_entity = result.source_entities[&child_authoring_uuid];
    let child_new_id = world
        .get_entity_id(child_entity)
        .expect("spawned child must have a NodeId");

    // Sanity: the fresh id must differ from the authoring id (it was reassigned).
    assert_ne!(child_new_id, child_authoring_uuid);

    // The parent's stored ref must now equal the child's fresh NodeId.
    let parent_authoring_uuid = Uuid::parse_str(parent_authoring).unwrap();
    let parent_entity = result.source_entities[&parent_authoring_uuid];
    let pending = world
        .get_component::<PendingScriptFields>(parent_entity)
        .expect("parent must have PendingScriptFields");
    let stored = std::str::from_utf8(&pending.scripts["RefHolder"]).unwrap();
    let parsed: toml::Table = toml::from_str(stored).unwrap();
    assert_eq!(
        parsed["TargetNode"].as_str(),
        Some(child_new_id.to_string().as_str()),
        "node ref must be remapped to the child's freshly-spawned NodeId"
    );
}

/// A node ref pointing OUTSIDE the asset (an authoring UUID not present among
/// the instantiated nodes) is left untouched — there is nothing to remap it to.
#[cfg(feature = "scripting")]
#[test]
fn instantiate_leaves_external_node_ref_untouched() {
    use acacia_scripting_core::field_map::{
        FieldBlobEntry, FieldEntry, FieldMapResource, FIELD_TAG_NODE_REF,
    };

    let entry = FieldBlobEntry {
        type_id: 0xF00D_0002_u64,
        type_aliases: vec![],
        blob_size: 16,
        blob_alignment: 1,
        fields: vec![FieldEntry {
            type_tag: FIELD_TAG_NODE_REF,
            ecs_offset: 0,
            name: "TargetNode".to_owned(),
            aliases: vec![],
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 16],
        dynamic_defaults: Vec::new(),
    };
    let type_id = entry.type_id;
    let mut field_map = FieldMapResource::from_entries(vec![entry]);
    field_map.register_name("RefHolder".to_owned(), type_id);

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.insert_resource(field_map);
    let registry = setup_registry();

    let external = "00000000-0000-0000-0000-0000000000ff";
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "External Ref Asset"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000a0"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.RefHolder]
TargetNode = "{external}"
"#
    );

    let result = instantiate_node_asset_with_sources(&mut world, &registry, &toml_str, None, None)
        .expect("instantiate must succeed");

    let root_authoring = Uuid::parse_str("00000000-0000-0000-0000-0000000000a0").unwrap();
    let root_entity = result.source_entities[&root_authoring];
    let pending = world
        .get_component::<PendingScriptFields>(root_entity)
        .expect("root must have PendingScriptFields");
    let stored = std::str::from_utf8(&pending.scripts["RefHolder"]).unwrap();
    let parsed: toml::Table = toml::from_str(stored).unwrap();
    assert_eq!(
        parsed["TargetNode"].as_str(),
        Some(external),
        "external node ref must be left untouched"
    );
}

/// Instantiating a node asset whose script holds a `List<Node>` (or `Node[]`)
/// pointing at sibling nodes must rewrite every in-asset authoring UUID stored
/// in the dynamic collection to the sibling's freshly-spawned NodeId, while
/// leaving a ref to a node outside the asset untouched. This is the dynamic-
/// collection counterpart of the fixed node-ref remap.
#[cfg(feature = "scripting")]
#[test]
fn instantiate_remaps_node_ref_collection_elements() {
    use acacia_scripting_core::field_map::{
        DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldMapResource, FIELD_TAG_NODE_REF,
    };

    // The script type "RefListHolder" has one dynamic list field "Targets"
    // whose elements are node refs (kind = List, element tag 18), mirroring the
    // C# generator's classification of `List<Node>`.
    let entry = FieldBlobEntry {
        type_id: 0xF00D_0003_u64,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry {
            kind: DynamicFieldKind::List,
            element_tag: FIELD_TAG_NODE_REF,
            key_tag: 0,
            value_tag: 0,
            name: "Targets".to_owned(),
            aliases: vec![],
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        }],
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    };
    let type_id = entry.type_id;
    let mut field_map = FieldMapResource::from_entries(vec![entry]);
    field_map.register_name("RefListHolder".to_owned(), type_id);

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.insert_resource(field_map);
    let registry = setup_registry();

    // Parent references two siblings by authoring id plus one external id that
    // is not part of this asset.
    let parent_authoring = "00000000-0000-0000-0000-0000000000a0";
    let child_a_authoring = "00000000-0000-0000-0000-0000000000b0";
    let child_b_authoring = "00000000-0000-0000-0000-0000000000c0";
    let external = "00000000-0000-0000-0000-0000000000ff";
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Ref List Remap Asset"
format_version = 1

[[node]]
id = "{parent_authoring}"
name = "Parent"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.RefListHolder]
Targets = ["{child_a_authoring}", "{external}", "{child_b_authoring}"]

[[node]]
id = "{child_a_authoring}"
name = "ChildA"
order = 1
dimension = "3d"
parent = "{parent_authoring}"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "{child_b_authoring}"
name = "ChildB"
order = 2
dimension = "3d"
parent = "{parent_authoring}"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result = instantiate_node_asset_with_sources(&mut world, &registry, &toml_str, None, None)
        .expect("instantiate must succeed");

    let child_a_uuid = Uuid::parse_str(child_a_authoring).unwrap();
    let child_b_uuid = Uuid::parse_str(child_b_authoring).unwrap();
    let child_a_new = world
        .get_entity_id(result.source_entities[&child_a_uuid])
        .expect("child A must have a NodeId");
    let child_b_new = world
        .get_entity_id(result.source_entities[&child_b_uuid])
        .expect("child B must have a NodeId");
    assert_ne!(child_a_new, child_a_uuid);
    assert_ne!(child_b_new, child_b_uuid);

    let parent_uuid = Uuid::parse_str(parent_authoring).unwrap();
    let parent_entity = result.source_entities[&parent_uuid];
    let pending = world
        .get_component::<PendingScriptFields>(parent_entity)
        .expect("parent must have PendingScriptFields");
    let stored = std::str::from_utf8(&pending.scripts["RefListHolder"]).unwrap();
    let parsed: toml::Table = toml::from_str(stored).unwrap();
    let targets = parsed["Targets"]
        .as_array()
        .expect("Targets must be an array");
    let actual: Vec<&str> = targets.iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(
        actual,
        vec![
            child_a_new.to_string().as_str(),
            external,
            child_b_new.to_string().as_str(),
        ],
        "in-asset node-ref elements must be remapped to fresh NodeIds; the external ref stays"
    );
}

/// Remapping covers dotted fixed fields, direct-ref collections and dictionary
/// shapes, and aggregate element/key/value leaves while leaving external ids,
/// malformed strings, and tag-17 asset refs intact.
#[cfg(feature = "scripting")]
#[test]
fn remap_node_ref_fields_walks_direct_and_aggregate_shapes() {
    use acacia_scripting_core::field_map::{
        AggregateLeaf, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldEntry,
        FieldMapResource, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_F32, DYNAMIC_TAG_I32,
        DYNAMIC_TAG_STRING, FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF,
    };

    let dynamic = |name: &str, kind, element_tag, key_tag, value_tag| DynamicFieldEntry {
        kind,
        element_tag,
        key_tag,
        value_tag,
        name: name.to_owned(),
        aliases: vec![],
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let entry = FieldBlobEntry {
        type_id: 0xF00D_0004,
        type_aliases: vec![],
        blob_size: 16,
        blob_alignment: 1,
        fields: vec![FieldEntry {
            type_tag: FIELD_TAG_NODE_REF,
            ecs_offset: 0,
            name: "Nested.Target".to_owned(),
            aliases: vec![],
        }],
        dynamic_fields: vec![
            dynamic("NodeSet", DynamicFieldKind::Set, FIELD_TAG_NODE_REF, 0, 0),
            dynamic(
                "NodesByName",
                DynamicFieldKind::Dictionary,
                0,
                DYNAMIC_TAG_STRING,
                FIELD_TAG_NODE_REF,
            ),
            dynamic(
                "NodesById",
                DynamicFieldKind::Dictionary,
                0,
                DYNAMIC_TAG_I32,
                FIELD_TAG_NODE_REF,
            ),
            dynamic("AssetSet", DynamicFieldKind::Set, FIELD_TAG_ASSET_REF, 0, 0),
            dynamic(
                "AssetsByName",
                DynamicFieldKind::Dictionary,
                0,
                DYNAMIC_TAG_STRING,
                FIELD_TAG_ASSET_REF,
            ),
            DynamicFieldEntry {
                kind: DynamicFieldKind::Array,
                element_tag: DYNAMIC_TAG_AGGREGATE,
                key_tag: 0,
                value_tag: 0,
                name: "AggregateArray".to_owned(),
                aliases: vec![],
                element_layout: vec![
                    AggregateLeaf {
                        path: "Target".to_owned(),
                        tag: FIELD_TAG_NODE_REF,
                        aliases: vec![],
                    },
                    AggregateLeaf {
                        path: "Weight".to_owned(),
                        tag: DYNAMIC_TAG_F32,
                        aliases: vec![],
                    },
                ],
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry {
                kind: DynamicFieldKind::Set,
                element_tag: DYNAMIC_TAG_AGGREGATE,
                key_tag: 0,
                value_tag: 0,
                name: "AggregateSet".to_owned(),
                aliases: vec![],
                element_layout: vec![AggregateLeaf {
                    path: "Nested.Target".to_owned(),
                    tag: FIELD_TAG_NODE_REF,
                    aliases: vec![],
                }],
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry {
                kind: DynamicFieldKind::Dictionary,
                element_tag: 0,
                key_tag: DYNAMIC_TAG_AGGREGATE,
                value_tag: DYNAMIC_TAG_AGGREGATE,
                name: "AggregateMap".to_owned(),
                aliases: vec![],
                element_layout: Vec::new(),
                key_layout: vec![AggregateLeaf {
                    path: "Target".to_owned(),
                    tag: FIELD_TAG_NODE_REF,
                    aliases: vec![],
                }],
                value_layout: vec![AggregateLeaf {
                    path: "Nested.Target".to_owned(),
                    tag: FIELD_TAG_NODE_REF,
                    aliases: vec![],
                }],
            },
        ],
        default_blob: vec![0; 16],
        dynamic_defaults: Vec::new(),
    };
    let mut field_map = FieldMapResource::from_entries(vec![entry]);
    field_map.register_name("MapSetRefs".to_owned(), 0xF00D_0004);

    let mut world = setup_world();
    world.insert_resource(field_map);

    let authored = Uuid::parse_str("00000000-0000-0000-0000-0000000000a1").unwrap();
    let spawned = Uuid::parse_str("10000000-0000-0000-0000-0000000000a1").unwrap();
    let external = Uuid::parse_str("00000000-0000-0000-0000-0000000000ff").unwrap();
    let mut remap = HashMap::new();
    remap.insert(authored, spawned);

    let mut fields: toml::Value = toml::from_str(&format!(
        r#"
Nested = {{ Target = "{authored}" }}
NodeSet = ["{authored}", "{external}", "not-a-uuid"]
NodesByName = {{ internal = "{authored}", external = "{external}" }}
NodesById = [[1, "{authored}"], [2, "{external}"]]
AssetSet = ["{authored}"]
AssetsByName = {{ asset = "{authored}" }}
AggregateArray = [{{ Target = "{authored}", Weight = 1.0 }}, {{ Target = "{external}", Weight = 2.0 }}]
AggregateSet = [{{ Nested = {{ Target = "{authored}" }} }}]
AggregateMap = [{{ Key = {{ Target = "{authored}" }}, Value = {{ Nested = {{ Target = "{authored}" }} }} }}]
"#
    ))
    .unwrap();

    remap_node_ref_fields(&world, "MapSetRefs", &mut fields, &remap);

    let table = fields.as_table().unwrap();
    assert_eq!(
        table["Nested"].as_table().unwrap()["Target"].as_str(),
        Some(spawned.to_string().as_str()),
        "dotted fixed node-ref metadata must traverse an authored nested TOML table"
    );
    let node_set = table["NodeSet"].as_array().unwrap();
    assert_eq!(node_set[0].as_str(), Some(spawned.to_string().as_str()));
    assert_eq!(node_set[1].as_str(), Some(external.to_string().as_str()));
    assert_eq!(node_set[2].as_str(), Some("not-a-uuid"));

    let by_name = table["NodesByName"].as_table().unwrap();
    assert_eq!(
        by_name["internal"].as_str(),
        Some(spawned.to_string().as_str())
    );
    assert_eq!(
        by_name["external"].as_str(),
        Some(external.to_string().as_str())
    );

    let by_id = table["NodesById"].as_array().unwrap();
    assert_eq!(by_id[0].as_array().unwrap()[0].as_integer(), Some(1));
    assert_eq!(
        by_id[0].as_array().unwrap()[1].as_str(),
        Some(spawned.to_string().as_str())
    );
    assert_eq!(
        by_id[1].as_array().unwrap()[1].as_str(),
        Some(external.to_string().as_str())
    );

    assert_eq!(
        table["AssetSet"].as_array().unwrap()[0].as_str(),
        Some(authored.to_string().as_str())
    );
    assert_eq!(
        table["AssetsByName"].as_table().unwrap()["asset"].as_str(),
        Some(authored.to_string().as_str())
    );

    let aggregate_array = table["AggregateArray"].as_array().unwrap();
    assert_eq!(
        aggregate_array[0].as_table().unwrap()["Target"].as_str(),
        Some(spawned.to_string().as_str())
    );
    assert_eq!(
        aggregate_array[1].as_table().unwrap()["Target"].as_str(),
        Some(external.to_string().as_str())
    );
    assert_eq!(
        aggregate_array[0].as_table().unwrap()["Weight"].as_float(),
        Some(1.0)
    );

    let aggregate_set = table["AggregateSet"].as_array().unwrap();
    assert_eq!(
        aggregate_set[0].as_table().unwrap()["Nested"]
            .as_table()
            .unwrap()["Target"]
            .as_str(),
        Some(spawned.to_string().as_str())
    );

    let aggregate_map = table["AggregateMap"].as_array().unwrap();
    let row = aggregate_map[0].as_table().unwrap();
    assert_eq!(
        row["Key"].as_table().unwrap()["Target"].as_str(),
        Some(spawned.to_string().as_str()),
        "aggregate dictionary keys may carry remapped node-ref leaves"
    );
    assert_eq!(
        row["Value"].as_table().unwrap()["Nested"]
            .as_table()
            .unwrap()["Target"]
            .as_str(),
        Some(spawned.to_string().as_str()),
        "aggregate dictionary values must remap nested node-ref leaves"
    );
}
