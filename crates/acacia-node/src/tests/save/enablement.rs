use super::test_support::*;
use super::*;

#[derive(Clone, Serialize, Deserialize, acacia_ecs::Component)]
struct Data {
    value: f32,
}

fn world_with_data() -> World {
    let mut world = setup_world();
    world.register_component::<Data>("Data");
    world.register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
    world
}

#[test]
fn ordinary_components_reject_authored_and_binary_enablement_metadata() {
    let mut world = world_with_data();
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<Data>(
        "Data",
        vec![acacia_api_desc::field_descriptor!(
            "value",
            "Value",
            FieldType::F32
        )],
    );
    let entity = spawn_3d(&mut world, LocalTransform3D::default());
    world.assign_id(entity);
    world.add_component(entity, Data { value: 7.0 });
    let saved = save_node(&world, &registry, Uuid::new_v4(), "Data", &[entity]).unwrap();
    let descriptor_id = registry
        .get_by_name("Data")
        .unwrap()
        .descriptor
        .id
        .to_string();
    assert!(!saved.nodes[0].components[&descriptor_id]
        .as_table()
        .unwrap()
        .contains_key(crate::COMPONENT_METADATA_TABLE));
    let mut loaded = world_with_data();
    crate::load::load_node_file(&mut loaded, &registry, &saved).unwrap();
    for authored in [false, true] {
        for enabled in [false, true] {
            let mut invalid = saved.clone();
            let key = if authored { "Data" } else { &descriptor_id };
            if authored {
                invalid.nodes[0].components.clear();
                invalid.nodes[0].components.insert(
                    key.into(),
                    acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
                        "value".into(),
                        acacia_binary::Value::Float(7.0),
                    )])),
                );
            }
            invalid.nodes[0]
                .components
                .get_mut(key)
                .unwrap()
                .as_table_mut()
                .unwrap()
                .insert(
                    crate::COMPONENT_METADATA_TABLE.into(),
                    acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
                        crate::COMPONENT_ENABLED_FIELD.into(),
                        acacia_binary::Value::Boolean(enabled),
                    )])),
                );
            let mut loaded = world_with_data();
            let error = if authored {
                let text = to_toml_string(&invalid).unwrap();
                crate::load::load_node(&mut loaded, &registry, &text).unwrap_err()
            } else {
                let bytes = crate::binary::write_binary(&invalid).unwrap();
                let decoded = crate::binary::read_binary(&bytes).unwrap();
                crate::load::load_node_file(&mut loaded, &registry, &decoded).unwrap_err()
            };
            assert!(
                error
                    .to_string()
                    .contains("does not support enablement metadata"),
                "{error}"
            );
            assert_eq!(loaded.entities(acacia_ecs::IncludeInactive).count(), 0);
        }
    }
}
