use super::*;
use crate::components::material::CombineMode2D;
use acacia_ecs::World;

/// Smoke test for the Stage 4 `material` sub-table on `ColliderProps2D`.
/// Hydrates a `ColliderProps2D` component from a TOML string via the
/// registered node-descriptor deserialize fn and asserts every material
/// field (friction, restitution, and both combine modes) round-trips
/// correctly. Required by CONTRIBUTING §"Before Opening A Pull Request"
/// (runtime-loading smoke test for descriptor changes).
#[test]
fn physics_material_2d_loads_from_node_descriptor() {
    let mut world = World::new();
    world.register_component::<ColliderProps2D>("ColliderProps2D");

    let mut registry = NodeComponentRegistry::new();
    register_collider_props_descriptor_2d(&mut registry);

    let toml_src = r#"
offset = [0.25, -0.5]
is_trigger = false
density = 2.0
contact_skin = 0.01

[material]
friction = 0.75
restitution = 0.4
friction_combine = "Maximum"
restitution_combine = "Multiply"
"#;
    let value: acacia_binary::Value = toml::from_str(toml_src).expect("parse ColliderProps2D TOML");

    let descriptor = registry
        .get_by_name("ColliderProps2D")
        .expect("ColliderProps2D descriptor must be registered");
    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &value)
        .expect("deserialize ColliderProps2D from TOML");

    let props = world
        .get_component::<ColliderProps2D>(entity)
        .expect("ColliderProps2D must be inserted");
    assert!((props.material.friction - 0.75).abs() < f32::EPSILON);
    assert!((props.material.restitution - 0.4).abs() < f32::EPSILON);
    assert_eq!(props.material.friction_combine, CombineMode2D::Maximum);
    assert_eq!(props.material.restitution_combine, CombineMode2D::Multiply);
}

#[test]
fn collider_2d_rejects_unknown_shapes_without_inserting_a_component() {
    let mut world = World::new();
    world.register_enableable_component::<Collider2D>("Collider2D");
    let mut registry = NodeComponentRegistry::new();
    register_collider_descriptor_2d(&mut registry);
    let descriptor = registry.get_by_name("Collider2D").unwrap();
    let entity = world.spawn();
    let mut fields = acacia_binary::Table::new();
    fields.insert(
        "shape".to_string(),
        acacia_binary::Value::String("future_shape".to_string()),
    );

    let error =
        (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(fields))
            .unwrap_err();

    assert!(error.to_string().contains("unknown shape 'future_shape'"));
    assert!(world.get_component::<Collider2D>(entity).is_none());
}
