use super::*;

#[test]
fn camera_zone_layers_default_to_all_and_round_trip() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_2d_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Camera2D").unwrap();
    let omitted = world.spawn();
    (descriptor.deserialize_fn)(
        &mut world,
        omitted,
        &acacia_binary::Value::Table(acacia_binary::Table::new()),
    )
    .unwrap();
    assert_eq!(world.get_component::<Camera2D>(omitted).unwrap().zone_layers, u32::MAX);
    let original = world.spawn();
    world.add_component(
        original,
        Camera2D {
            zone_layers: 0b1010,
            ..Default::default()
        },
    );
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, original)
        .unwrap()
        .unwrap();
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();
    assert_eq!(world.get_component::<Camera2D>(loaded).unwrap().zone_layers, 0b1010);
}

#[test]
fn authored_zone_layers_select_all_layers() {
    let value = Camera2D::default_component_value();
    assert_eq!(
        value
            .as_table()
            .and_then(|table| table.get("ZoneLayers"))
            .and_then(acacia_binary::Value::as_integer),
        Some(i64::from(u32::MAX)),
        "authored camera zone layers default to all layers"
    );
}

#[test]
fn camera_zone_anchor_round_trips_via_node_uuid() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let mut registry = NodeComponentRegistry::new();
    register_camera_2d_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Camera2D").unwrap();

    let anchor = world.spawn();
    world.assign_id(anchor);
    let camera_entity = world.spawn();
    world.add_component(
        camera_entity,
        Camera2D {
            zone_anchor: Some(anchor),
            ..Default::default()
        },
    );

    let encoded = (descriptor.serialize_fn.as_ref().unwrap())(&world, camera_entity)
        .unwrap()
        .unwrap();
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &encoded).unwrap();
    assert_eq!(
        world.get_component::<Camera2D>(loaded).unwrap().zone_anchor,
        Some(anchor)
    );
}
