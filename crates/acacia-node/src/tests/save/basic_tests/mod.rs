#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::transform2d::LocalTransform2D;

use super::test_support::*;
use super::*;

#[cfg(feature = "dimension-3d")]
#[test]
fn save_simple_hierarchy() {
    let mut world = setup_world();
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<Speed>(
        "Speed",
        vec![acacia_api_desc::field_descriptor!(
            "value",
            "Value",
            FieldType::F32
        )],
    );
    let speed_component_key = registry
        .get_by_name("Speed")
        .unwrap()
        .descriptor
        .id
        .to_string();

    let parent = spawn_3d(
        &mut world,
        LocalTransform3D {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    let parent_id = world.assign_id(parent);
    world.add_component(parent, Speed { value: 5.0 });

    let child = spawn_3d(
        &mut world,
        LocalTransform3D {
            position: Vec3::new(4.0, 5.0, 6.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    let child_id = world.assign_id(child);
    world.set_parent(child, parent);

    let node_file_id = Uuid::new_v4();
    let tree = save_node(
        &world,
        &registry,
        node_file_id,
        "Test Tree",
        &[parent, child],
    )
    .unwrap();

    assert_eq!(tree.nodes.len(), 2);
    assert_eq!(tree.nodes[0].id, parent_id);
    assert_eq!(tree.nodes[1].id, child_id);
    assert_eq!(tree.nodes[1].parent, Some(parent_id));
    assert!(tree.nodes[0].components.contains_key(&speed_component_key));
}

#[test]
fn save_rejects_empty_entity_set() {
    let world = setup_world();
    let registry = NodeComponentRegistry::new();

    let result = save_node(&world, &registry, Uuid::new_v4(), "Empty", &[]);

    assert!(matches!(result, Err(NodeError::InvalidRootCount(0))));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn save_rejects_multiple_roots() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();

    let root_a = world.spawn();
    world.assign_id(root_a);
    world.add_component(root_a, LocalTransform3D::default());

    let root_b = world.spawn();
    world.assign_id(root_b);
    world.add_component(root_b, LocalTransform3D::default());

    let result = save_node(
        &world,
        &registry,
        Uuid::new_v4(),
        "MultiRoot",
        &[root_a, root_b],
    );

    assert!(matches!(result, Err(NodeError::InvalidRootCount(2))));
}

/// A 3D-marked entity that also carries a `LocalTransform2D` component is a
/// marker/component disagreement: save refuses it rather than guessing.
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn save_rejects_entity_with_both_2d_and_3d_transforms() {
    let mut world = setup_world();
    world.register_component::<LocalTransform2D>("LocalTransform2D");
    let registry = NodeComponentRegistry::new();

    let entity = spawn_3d(&mut world, LocalTransform3D::default());
    let id = world.assign_id(entity);
    world.add_component(
        entity,
        LocalTransform2D {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    let result = save_node(&world, &registry, Uuid::new_v4(), "Mixed", &[entity]);

    assert!(
        matches!(result, Err(NodeError::MarkerComponentMismatch { node, .. }) if node == id),
        "expected MarkerComponentMismatch, got {result:?}"
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn sibling_order_matches_children_list() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();

    let parent = spawn_3d(&mut world, LocalTransform3D::default());
    world.assign_id(parent);

    let child_a = spawn_3d(&mut world, LocalTransform3D::default());
    world.assign_id(child_a);
    world.set_parent(child_a, parent);

    let child_b = spawn_3d(&mut world, LocalTransform3D::default());
    world.assign_id(child_b);
    world.set_parent(child_b, parent);

    let child_c = spawn_3d(&mut world, LocalTransform3D::default());
    world.assign_id(child_c);
    world.set_parent(child_c, parent);

    let node_file_id = Uuid::new_v4();
    let tree = save_node(
        &world,
        &registry,
        node_file_id,
        "Order Test",
        &[parent, child_a, child_b, child_c],
    )
    .unwrap();

    assert_eq!(tree.nodes[1].order, 0);
    assert_eq!(tree.nodes[2].order, 10);
    assert_eq!(tree.nodes[3].order, 20);
}

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn save_produces_valid_toml() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();

    let entity = spawn_3d(&mut world, LocalTransform3D::default());
    world.assign_id(entity);

    let node_file_id = Uuid::new_v4();
    let tree = save_node(&world, &registry, node_file_id, "TOML Test", &[entity]).unwrap();
    let toml_str = to_toml_string(&tree).unwrap();

    let parsed: NodeFile = toml::from_str(&toml_str).unwrap();
    assert_eq!(parsed.header.name, "TOML Test");
    assert_eq!(parsed.header.format_version, 1);
    assert_eq!(parsed.nodes.len(), 1);
    assert_eq!(parsed.nodes[0].dimension.as_deref(), Some("3d"));
    assert!(parsed.nodes[0].transform_3d.is_some());
    assert!(parsed.nodes[0].transform_2d.is_none());
}
#[cfg(all(feature = "managed-scripting", feature = "dimension-3d"))]
#[test]
fn save_scripts_from_active_managed_script_store() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();

    let entity = spawn_3d(&mut world, LocalTransform3D::default());
    world.assign_id(entity);

    let script_type_id = ScriptTypeId(0xA11CE);
    let field_entry = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id: script_type_id.0,
        layout_fingerprint: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 0,
            ecs_offset: 0,
            name: "New.Speed".to_string(),
        }],
        dynamic_fields: vec![DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            kind: DynamicFieldKind::Scalar,
            element_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_STRING,
            name: "label".to_string(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        }],
        default_blob: vec![0; 4],
        dynamic_defaults: Vec::new(),
    });
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        script_type_id,
        "EnemyAI".to_string(),
        field_entry.layout_fingerprint,
        CallbackMask::ALL,
    );
    script_types.register_field_blob(script_type_id, 4, 4, 4);
    world.insert_resource(script_types);

    let mut field_map = FieldMapResource::from_entries(vec![field_entry]);
    field_map.register_name("EnemyAI".to_string(), script_type_id.0);
    world.insert_resource(field_map);

    let speed = 2.5f32.to_le_bytes();
    let mut dynamic_fields = DynamicScriptFields::default();
    let mut label = Vec::new();
    label.extend_from_slice(&5i32.to_le_bytes());
    label.extend_from_slice(b"brute");
    dynamic_fields.set(
        script_type_id.0,
        "label".to_string(),
        DynamicFieldValue::binary(label),
    );
    insert_managed_script(
        &mut world,
        entity,
        script_type_id,
        speed.to_vec(),
        dynamic_fields,
    );
    acacia_scripting_core::managed_component::set_enabled(
        &mut world,
        entity,
        script_type_id,
        false,
    )
    .unwrap();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(
        "EnemyAI".to_string(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::from_iter([(
            "Unknown".to_string(),
            acacia_binary::Value::String("preserved".to_string()),
        )]))
        .unwrap(),
    );
    PendingScriptFields::register(&mut world);
    world.add_component(entity, pending);

    let tree = save_node(&world, &registry, Uuid::new_v4(), "ScriptBlob", &[entity]).unwrap();

    let script = tree.nodes[0]
        .scripts
        .get("EnemyAI")
        .and_then(acacia_binary::Value::as_table)
        .expect("active script blob should save as a script table");
    assert_eq!(
        script
            .get("New.Speed")
            .and_then(acacia_binary::Value::as_float),
        Some(2.5)
    );
    assert_eq!(
        script.get("Unknown").and_then(acacia_binary::Value::as_str),
        Some("preserved")
    );
    assert_eq!(
        script.get("label").and_then(acacia_binary::Value::as_str),
        Some("brute")
    );
    assert!(!crate::file::component_table_enabled(script));
}

#[cfg(feature = "dimension-3d")]
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit a load restores"
)]
fn disabled_component_round_trips_through_binary_nodes() {
    let mut world = setup_world();
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<Speed>(
        "Speed",
        vec![acacia_api_desc::field_descriptor!(
            "value",
            "Value",
            FieldType::F32
        )],
    );
    let entity = spawn_3d(&mut world, LocalTransform3D::default());
    let id = world.assign_id(entity);
    world.add_component(entity, Speed { value: 7.0 });
    world.set_component_enabled::<Speed>(entity, false);
    let saved = save_node(
        &world,
        &registry,
        Uuid::new_v4(),
        "Disabled component",
        &[entity],
    )
    .unwrap();
    let key = registry
        .get_by_name("Speed")
        .unwrap()
        .descriptor
        .id
        .to_string();
    assert!(!crate::component_table_enabled(
        saved.nodes[0].components[&key].as_table().unwrap()
    ));
    let bytes = crate::binary::write_binary(&saved).unwrap();
    let parsed = crate::binary::read_binary(&bytes).unwrap();
    let mut loaded = setup_world();
    loaded.register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
    crate::load::load_node_file(&mut loaded, &registry, &parsed).unwrap();
    let restored = loaded.lookup_by_id(id).unwrap();
    assert!(!loaded.is_component_enabled::<Speed>(restored));
    assert_eq!(loaded.get_component::<Speed>(restored).unwrap().value, 7.0);
}

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn inactive_nodes_preserve_transforms_through_text_and_binary() {
    for dimension in [NodeDimension::D2, NodeDimension::D3] {
        let mut world = setup_world();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        let entity = world.spawn();
        let id = world.assign_id(entity);
        world.add_component(entity, dimension);
        match dimension {
            NodeDimension::D2 => {
                world.add_component(entity, LocalTransform2D::default());
                assert!(!world.set_instance_enabled_by_id(
                    entity,
                    acacia_core::ComponentTypeId::of::<LocalTransform2D>(),
                    0,
                    false
                ));
                world.set_active(entity, false);
            }
            NodeDimension::D3 => {
                world.add_component(entity, LocalTransform3D::default());
                assert!(!world.set_instance_enabled_by_id(
                    entity,
                    acacia_core::ComponentTypeId::of::<LocalTransform3D>(),
                    0,
                    false
                ));
                world.set_active(entity, false);
            }
            _ => unreachable!(),
        }
        let mut registry = NodeComponentRegistry::new();
        crate::plugin::register_disabled_node_descriptor(&mut registry);
        assert!(!world.is_active_in_hierarchy(entity));
        let saved = save_node(
            &world,
            &registry,
            Uuid::new_v4(),
            "Inactive node",
            &[entity],
        )
        .unwrap();
        let text = toml::to_string(&saved).unwrap();
        let text_file = crate::parse_node_file(&text).unwrap();
        let bytes = crate::binary::write_binary(&text_file).unwrap();
        let parsed = crate::binary::read_binary(&bytes).unwrap();
        let mut loaded = setup_world();
        loaded.register_component::<acacia_ecs::Disabled>("Disabled");
        loaded.register_component::<LocalTransform2D>("LocalTransform2D");
        loaded.register_component::<acacia_ecs::GlobalTransform2D>("GlobalTransform2D");
        loaded.register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
        crate::load::load_node_file(&mut loaded, &registry, &parsed).unwrap();
        let restored = loaded.lookup_by_id(id).unwrap();
        match dimension {
            NodeDimension::D2 => {
                assert!(loaded.get_component::<LocalTransform2D>(restored).is_some());
                assert!(!loaded.is_active_in_hierarchy(restored));
            }
            NodeDimension::D3 => {
                assert!(loaded.get_component::<LocalTransform3D>(restored).is_some());
                assert!(!loaded.is_active_in_hierarchy(restored));
            }
            _ => unreachable!(),
        }
    }
}

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn authored_transforms_reject_enablement_metadata() {
    for dimension in ["2d", "3d"] {
        for enabled in [false, true] {
            let text = format!(
                r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Invalid transform enablement"
format_version = 1
[[node]]
id = "00000000-0000-0000-0000-000000000002"
name = "Node"
dimension = "{dimension}"
[node.transform_{dimension}.__acacia]
enabled = {enabled}
"#
            );
            let error = crate::parse_node_file(&text).unwrap_err().to_string();
            assert!(error.contains("__acacia"), "{error}");
        }
    }
}

/// The engine's own transform and `Disabled` registrations save the node's
/// transform table and the `Disabled` marker but never a global transform, and
/// a load saves back to the same file.
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn engine_transforms_and_disabled_marker_round_trip_through_save_and_load() {
    for dimension in [NodeDimension::D2, NodeDimension::D3] {
        let mut world = World::new();
        crate::plugin::ensure_node_runtime(&mut world);
        let registry = world.remove_resource::<NodeComponentRegistry>().unwrap();
        let entity = world.spawn();
        let id = world.assign_id(entity);
        world.add_component(entity, dimension);
        match dimension {
            NodeDimension::D2 => {
                world.add_component(
                    entity,
                    LocalTransform2D {
                        position: Vec2::new(1.0, 2.0),
                        rotation: 0.5,
                        scale: Vec2::new(3.0, 4.0),
                    },
                );
                world.add_component(entity, acacia_ecs::GlobalTransform2D::identity());
            }
            NodeDimension::D3 => {
                world.add_component(
                    entity,
                    LocalTransform3D {
                        position: Vec3::new(1.0, 2.0, 3.0),
                        rotation: Quat::IDENTITY,
                        scale: Vec3::splat(2.0),
                    },
                );
                world.add_component(entity, acacia_ecs::GlobalTransform3D::identity());
            }
            _ => unreachable!(),
        }
        world.add_component(entity, acacia_ecs::Disabled);
        let file_id = Uuid::new_v4();
        let saved = save_node(&world, &registry, file_id, "Round trip", &[entity]).unwrap();
        let disabled_key = registry
            .get_by_name("acacia.core.Disabled")
            .unwrap()
            .descriptor
            .id
            .to_string();
        let node = &saved.nodes[0];
        assert_eq!(node.components.keys().collect::<Vec<_>>(), [&disabled_key]);
        assert_eq!(node.transform_2d.is_some(), dimension == NodeDimension::D2);
        assert_eq!(node.transform_3d.is_some(), dimension == NodeDimension::D3);

        let text = toml::to_string(&saved).unwrap();
        let mut loaded = World::new();
        crate::plugin::ensure_node_runtime(&mut loaded);
        crate::load::load_node_file(
            &mut loaded,
            &registry,
            &crate::parse_node_file(&text).unwrap(),
        )
        .unwrap();
        let restored = loaded.lookup_by_id(id).unwrap();
        assert!(
            loaded
                .get_component::<acacia_ecs::Disabled>(restored)
                .is_some()
        );
        let resaved = save_node(&loaded, &registry, file_id, "Round trip", &[restored]).unwrap();
        assert_eq!(toml::to_string(&resaved).unwrap(), text);
    }
}
