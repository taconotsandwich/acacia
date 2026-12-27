use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_ecs::World;

#[test]
fn descriptor_round_trips_and_validates() {
    let mut world = World::new();
    world.register_component::<SortingGroup>("SortingGroup");
    let mut registry = NodeComponentRegistry::new();
    register_sorting_group_descriptor(&mut registry);

    let entity = world.spawn();
    world.add_component(
        entity,
        SortingGroup::new()
            .with_sort_layer(SortLayer::new(4))
            .with_sort_order(SortOrder::new(-12)),
    );

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let v = (d.serialize_fn.as_ref().unwrap())(&world, entity).unwrap().unwrap();
    let loaded = world.spawn();
    (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

    let group = world.get_component::<SortingGroup>(loaded).unwrap();
    assert_eq!(group.sort_layer(), SortLayer::new(4));
    assert_eq!(group.sort_order(), SortOrder::new(-12));
    drop(group);

    // Defaults on empty table.
    let empty_e = world.spawn();
    (d.deserialize_fn)(
        &mut world,
        empty_e,
        &acacia_binary::Value::Table(acacia_binary::Table::new()),
    )
    .unwrap();
    let default_group = world.get_component::<SortingGroup>(empty_e).unwrap();
    assert_eq!(*default_group, SortingGroup::default());
    drop(default_group);

    // Out-of-range layer and order fail deserialization.
    let mut bad_layer = acacia_binary::Table::new();
    bad_layer.insert("SortLayer".into(), acacia_binary::Value::Integer(256));
    let bad_e1 = world.spawn();
    assert!(matches!(
        (d.deserialize_fn)(&mut world, bad_e1, &acacia_binary::Value::Table(bad_layer)),
        Err(NodeError::ComponentDeserialize { .. })
    ));

    let mut bad_order = acacia_binary::Table::new();
    bad_order.insert("SortOrder".into(), acacia_binary::Value::Integer(40_000));
    let bad_e2 = world.spawn();
    assert!(matches!(
        (d.deserialize_fn)(&mut world, bad_e2, &acacia_binary::Value::Table(bad_order)),
        Err(NodeError::ComponentDeserialize { .. })
    ));

    let defaults = (d.default_fn.as_ref().unwrap())().unwrap();
    let table = defaults.as_table().unwrap();
    assert_eq!(table.get("SortLayer").and_then(|v| v.as_integer()), Some(0));
    assert_eq!(table.get("SortOrder").and_then(|v| v.as_integer()), Some(0));
}
