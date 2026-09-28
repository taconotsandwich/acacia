use super::*;
use acacia_binary::Value;
use acacia_ecs::World;
use acacia_node::node_component::equivalence::{descriptor_report, value_report};
use acacia_node::NodeComponent;

/// The `DescriptorId` and both `FieldId`s of `ParallaxLayer`, spelled out.
///
/// These UUIDs are a cross-process contract: baked node files and the
/// managed side address this component and its fields by them. They are the
/// values the hand-written descriptor produced before the derive replaced
/// it, so any change to the descriptor key, the field names or the field
/// order that would silently re-seed them fails here instead.
const PARALLAX_DESCRIPTOR_PIN: &str = "\
component ParallaxLayer
key acacia.render2d.ParallaxLayer
id 69967e89-7414-5160-923c-7a66d23ce5ff
display Parallax Layer
category Rendering
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires2D
required 0
layout_hash None
field 0 ScrollX
  id 3b92cf7a-305c-5001-968d-2b1d41e9e760
  type F32
  display Scroll X
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 1 ScrollY
  id 11aa0e7a-c91a-50a6-ac09-b2580b4ad6f0
  type F32
  display Scroll Y
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
";

/// The authored table a freshly added `ParallaxLayer` starts from.
const PARALLAX_DEFAULT_VALUE_PIN: &str = "\
table
  ScrollX = float 1.0
  ScrollY = float 1.0
";

#[test]
fn parallax_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_report(&ParallaxLayer::component_descriptor()),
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

/// A table carrying neither key decodes to the factor that moves a layer
/// with the camera, not to the vector type's own zero.
#[test]
fn absent_scroll_keys_decode_to_their_own_defaults() {
    let mut world = World::new();
    world.register_enableable_component::<ParallaxLayer>("ParallaxLayer");
    let mut registry = NodeComponentRegistry::new();
    register_parallax_layer_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("ParallaxLayer").unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(Table::new())).unwrap();

    let layer = world.get_component::<ParallaxLayer>(entity).unwrap();
    assert_eq!(layer.scroll_factor, Vec2::ONE);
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
    let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
        .unwrap()
        .unwrap();
    let loaded = world.spawn();
    (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

    assert!(world.get_component::<YSort>(loaded).is_some());
}

#[test]
fn parallax_descriptor_round_trips() {
    let mut world = World::new();
    world.register_enableable_component::<ParallaxLayer>("ParallaxLayer");
    let mut registry = NodeComponentRegistry::new();
    register_parallax_layer_descriptor(&mut registry);

    let e = world.spawn();
    world.add_component(
        e,
        ParallaxLayer {
            scroll_factor: Vec2::new(0.5, 0.7),
        },
    );

    let d = registry.get_by_name("ParallaxLayer").unwrap();
    let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
        .unwrap()
        .unwrap();
    let loaded = world.spawn();
    (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

    let p = world.get_component::<ParallaxLayer>(loaded).unwrap();
    assert_eq!(p.scroll_factor, Vec2::new(0.5, 0.7));
}
