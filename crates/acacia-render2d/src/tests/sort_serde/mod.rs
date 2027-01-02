use super::*;
use acacia_binary::Value;
use acacia_ecs::World;
use acacia_node::NodeComponent;
use acacia_node::node_component::equivalence::{descriptor_id_report, value_report};

/// The `DescriptorId` and `FieldId`s of `ParallaxLayer`, spelled out.
///
/// `ScrollX` (field 0) and `ScrollY` (field 1) keep their historical UUIDv5s so
/// existing `.node` files and managed descriptors stay compatible.
const PARALLAX_DESCRIPTOR_PIN: &str = "\
key acacia.render2d.ParallaxLayer
id 69967e89-7414-5160-923c-7a66d23ce5ff
field 0 ScrollX
  id 3b92cf7a-305c-5001-968d-2b1d41e9e760
field 1 ScrollY
  id 11aa0e7a-c91a-50a6-ac09-b2580b4ad6f0
field 2 RepeatSizeX
  id f7528fca-99d0-5b25-9c22-ea899834cfa4
field 3 RepeatSizeY
  id a94d42f7-76ea-5164-a361-0b3fc84c8337
field 4 AutoscrollX
  id e087ad08-2eeb-5428-b293-eb026602c221
field 5 AutoscrollY
  id 825da618-295b-5c08-a150-c55112f46e30
field 6 Clock
  id 67dad48b-37ef-5178-a25d-8775ccf40f91
";

/// The authored table a freshly added `ParallaxLayer` starts from.
const PARALLAX_DEFAULT_VALUE_PIN: &str = "\
table
  AutoscrollX = float 0.0
  AutoscrollY = float 0.0
  Clock = string \"game\"
  RepeatSizeX = float 0.0
  RepeatSizeY = float 0.0
  ScrollX = float 1.0
  ScrollY = float 1.0
";

#[test]
fn parallax_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_id_report(&ParallaxLayer::component_descriptor()),
        PARALLAX_DESCRIPTOR_PIN
    );
}

#[test]
fn parallax_authored_default_is_unchanged() {
    assert_eq!(
        value_report(&ParallaxLayer::default_component_value()),
        PARALLAX_DEFAULT_VALUE_PIN
    );
}

/// A table carrying no keys decodes to `Scroll = (1, 1)`, `RepeatSize = (0, 0)`,
/// `Autoscroll = (0, 0)`, and `Clock = "game"`.
#[test]
fn absent_scroll_keys_decode_to_their_own_defaults() {
    let mut world = World::new();
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    let mut registry = NodeComponentRegistry::new();
    register_parallax_layer_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("ParallaxLayer").unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(Table::new())).unwrap();

    let layer = *world.get_component::<ParallaxLayer>(entity).unwrap();
    assert_eq!(layer.scroll_factor(), Vector2::ONE);
    assert_eq!(layer.repeat_size(), Vector2::ZERO);
    assert_eq!(layer.autoscroll(), Vector2::ZERO);
    assert_eq!(layer.clock(), acacia_core::ClockId::GAME);
}

/// Saved `.node` files containing only `ScrollX` and `ScrollY` load cleanly
/// with `RepeatSize = (0, 0)`, `Autoscroll = (0, 0)`, and `Clock = "game"`.
#[test]
fn legacy_scroll_only_table_loads_with_new_defaults_and_rejects_negative_repeat() {
    let mut world = World::new();
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    let mut registry = NodeComponentRegistry::new();
    register_parallax_layer_descriptor(&mut registry);
    let descriptor = registry.get_by_name("ParallaxLayer").unwrap();

    let legacy = Table::from([
        ("ScrollX".to_owned(), Value::Float(0.25)),
        ("ScrollY".to_owned(), Value::Float(0.75)),
    ]);
    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(legacy)).unwrap();
    let layer = *world.get_component::<ParallaxLayer>(entity).unwrap();
    assert_eq!(layer.scroll_factor(), Vector2::new(0.25, 0.75));
    assert_eq!(layer.repeat_size(), Vector2::ZERO);
    assert_eq!(layer.autoscroll(), Vector2::ZERO);
    assert_eq!(layer.clock(), acacia_core::ClockId::GAME);

    let bad_repeat = Table::from([("RepeatSizeX".to_owned(), Value::Float(-1.0))]);
    let bad_entity = world.spawn();
    assert!((descriptor.deserialize_fn)(&mut world, bad_entity, &Value::Table(bad_repeat)).is_err());

    let bad_clock = Table::from([("Clock".to_owned(), Value::String(String::new()))]);
    assert!((descriptor.deserialize_fn)(&mut world, bad_entity, &Value::Table(bad_clock)).is_err());
}

#[test]
fn ysort_descriptor_round_trips_marker() {
    let mut world = World::new();
    world.register_component::<YSort>("YSort");
    let mut registry = NodeComponentRegistry::new();
    register_ysort_descriptor(&mut registry);

    let e = world.spawn();
    world.add_component(e, YSort);

    let d = registry.get_by_name("YSort").unwrap();
    let v = (d.serialize_fn.as_ref().unwrap())(&world, e).unwrap().unwrap();
    let loaded = world.spawn();
    (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

    assert!(world.get_component::<YSort>(loaded).is_some());
}

#[test]
fn parallax_descriptor_round_trips() {
    let mut world = World::new();
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    let mut registry = NodeComponentRegistry::new();
    register_parallax_layer_descriptor(&mut registry);

    let e = world.spawn();
    world.add_component(
        e,
        ParallaxLayer::default()
            .with_scroll_factor(Vector2::new(0.5, 0.7))
            .unwrap()
            .with_repeat_size(Vector2::new(64.0, 32.0))
            .unwrap()
            .with_autoscroll(Vector2::new(-12.0, 3.5))
            .unwrap()
            .with_clock(acacia_core::ClockId::REAL),
    );

    let d = registry.get_by_name("ParallaxLayer").unwrap();
    let v = (d.serialize_fn.as_ref().unwrap())(&world, e).unwrap().unwrap();
    let loaded = world.spawn();
    (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

    let p = world.get_component::<ParallaxLayer>(loaded).unwrap();
    assert_eq!(p.scroll_factor(), Vector2::new(0.5, 0.7));
    assert_eq!(p.repeat_size(), Vector2::new(64.0, 32.0));
    assert_eq!(p.autoscroll(), Vector2::new(-12.0, 3.5));
    assert_eq!(p.clock(), acacia_core::ClockId::REAL);
}
