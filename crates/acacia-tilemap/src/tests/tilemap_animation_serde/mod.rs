use super::*;
use acacia_ecs::World;

fn registry() -> NodeComponentRegistry {
    let mut registry = NodeComponentRegistry::new();
    register_tilemap_animator_descriptor(&mut registry);
    registry
}

#[test]
fn descriptor_round_trips_all_authored_fields() {
    let mut world = World::new();
    world.register_component::<TilemapAnimator>(SCHEMA_NAME);
    let registry = registry();
    let clip_id = AssetId::new();
    let mut animator = TilemapAnimator::new(Handle::new(clip_id));
    animator.set_speed(1.5);
    animator.set_autoplay(true);
    let source = world.spawn();
    world.add_component(source, animator);

    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, source)
        .unwrap()
        .unwrap();
    let loaded = world.spawn();
    (descriptor.deserialize_fn)(&mut world, loaded, &value).unwrap();
    let animator = world.get_component::<TilemapAnimator>(loaded).unwrap();
    assert_eq!(animator.clip().id(), clip_id);
    assert_eq!(animator.speed(), 1.5);
    assert!(animator.autoplay());
    assert!(animator.is_playing());
}

#[test]
fn descriptor_requires_every_field_and_rejects_unknown_fields() {
    let mut world = World::new();
    world.register_component::<TilemapAnimator>(SCHEMA_NAME);
    let registry = registry();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
    let mut table = acacia_binary::Table::new();
    table.insert(
        "Clip".into(),
        acacia_binary::Value::String(AssetId::new().to_string()),
    );
    table.insert("Speed".into(), acacia_binary::Value::Float(1.0));
    let entity = world.spawn();
    assert!(
        (descriptor.deserialize_fn)(
            &mut world,
            entity,
            &acacia_binary::Value::Table(table.clone())
        )
        .is_err()
    );

    table.insert("Autoplay".into(), acacia_binary::Value::Boolean(false));
    table.insert(
        "Mode".into(),
        acacia_binary::Value::String("unsupported".into()),
    );
    assert!(
        (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table))
            .is_err()
    );
}
