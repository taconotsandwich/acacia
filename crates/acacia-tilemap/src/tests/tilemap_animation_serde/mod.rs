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
fn an_absent_field_takes_the_default_of_a_new_animator() {
    let mut world = World::new();
    world.register_component::<TilemapAnimator>(SCHEMA_NAME);
    let registry = registry();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
    let mut decode = |text: &str| {
        let entity = world.spawn();
        (descriptor.deserialize_fn)(&mut world, entity, &toml::from_str(text).unwrap()).unwrap();
        let animator = world.get_component::<TilemapAnimator>(entity).unwrap();
        (animator.clip().id(), animator.speed(), animator.autoplay())
    };

    let new = TilemapAnimator::new(Handle::new(AssetId::NIL));
    assert_eq!(decode(""), (AssetId::NIL, new.speed(), new.autoplay()));
    assert_eq!(decode("Speed = 2.5"), (AssetId::NIL, 2.5, new.autoplay()));
    assert_eq!(decode("Autoplay = true"), (AssetId::NIL, new.speed(), true));
}

#[test]
fn a_field_that_does_not_decode_and_an_unknown_field_are_refused() {
    let mut world = World::new();
    world.register_component::<TilemapAnimator>(SCHEMA_NAME);
    let registry = registry();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
    for text in [
        "Clip = 1",
        "Clip = \"not an id\"",
        "Speed = \"fast\"",
        "Speed = inf",
        "Autoplay = 1",
        "Mode = \"unsupported\"",
    ] {
        let entity = world.spawn();
        assert!(
            (descriptor.deserialize_fn)(&mut world, entity, &toml::from_str(text).unwrap()).is_err(),
            "{text}"
        );
        assert!(world.get_component::<TilemapAnimator>(entity).is_none(), "{text}");
    }
}
