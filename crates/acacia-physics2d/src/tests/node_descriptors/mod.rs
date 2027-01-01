mod joint;

use super::*;
use acacia_core::{CombineMode, Vector2};
use acacia_ecs::World;

use crate::components::ColliderShape2D;

/// A stored `Collider2D` loads its shape table and every shared property
/// through the registered node-descriptor deserialize fn.
#[test]
fn collider_2d_loads_from_node_descriptor() {
    let mut world = World::new();
    world.register_component::<Collider2D>("Collider2D");

    let mut registry = NodeComponentRegistry::new();
    register_collider_descriptor_2d(&mut registry);

    let toml_src = r#"
offset = [0.25, -0.5]
is_trigger = false
density = 2.0
contact_skin = 0.01
friction = 0.75
restitution = 0.4
friction_combine = "Maximum"
restitution_combine = "Multiply"

[shape]
type = "Circle"
radius = 1.5

[filter]
membership = 2
mask = 5
"#;
    let value: acacia_binary::Value = toml::from_str(toml_src).expect("parse Collider2D TOML");

    let descriptor = registry
        .get_by_name("Collider2D")
        .expect("Collider2D descriptor must be registered");
    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &value).expect("deserialize Collider2D from TOML");

    let collider = world
        .get_component::<Collider2D>(entity)
        .expect("Collider2D must be inserted");
    assert_eq!(collider.shape(), &ColliderShape2D::Circle { radius: 1.5 });
    assert_eq!(collider.offset(), Vector2::new(0.25, -0.5));
    assert!((collider.friction() - 0.75).abs() < f32::EPSILON);
    assert!((collider.restitution() - 0.4).abs() < f32::EPSILON);
    assert_eq!(collider.friction_combine(), CombineMode::Maximum);
    assert_eq!(collider.restitution_combine(), CombineMode::Multiply);
    assert_eq!(collider.filter().membership.value(), 2);
    assert_eq!(collider.filter().mask.value(), 5);
    assert_eq!(collider.density(), 2.0);
}

#[test]
fn collider_2d_rejects_unknown_shapes_without_inserting_a_component() {
    let mut world = World::new();
    world.register_component::<Collider2D>("Collider2D");
    let mut registry = NodeComponentRegistry::new();
    register_collider_descriptor_2d(&mut registry);
    let descriptor = registry.get_by_name("Collider2D").unwrap();
    let entity = world.spawn();
    let mut shape = acacia_binary::Table::new();
    shape.insert(
        "type".to_string(),
        acacia_binary::Value::String("FutureShape".to_string()),
    );
    let mut fields = acacia_binary::Table::new();
    fields.insert("shape".to_string(), acacia_binary::Value::Table(shape));

    let error = (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(fields)).unwrap_err();

    assert!(error.to_string().contains("FutureShape"), "{error}");
    assert!(world.get_component::<Collider2D>(entity).is_none());
}
