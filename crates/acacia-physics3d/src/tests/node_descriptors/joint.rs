//! `Joint3D` in a node file.

use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Vector3};
use acacia_ecs::World;
use acacia_node::{NodeComponentRegistry, NodeError};
use acacia_physics_core::JointMotor;
use serde_json::json;

use crate::components::joint::{Joint3D, JointKind3D};
use crate::node_descriptors::register_joint_descriptor_3d;

fn world_and_registry() -> (World, NodeComponentRegistry) {
    let mut world = World::new();
    world.register_component::<Joint3D>("Joint3D");
    let mut registry = NodeComponentRegistry::new();
    register_joint_descriptor_3d(&mut registry);
    (world, registry)
}

fn load(world: &mut World, registry: &NodeComponentRegistry, stored: serde_json::Value) -> Result<Entity, NodeError> {
    let value = acacia_binary::to_value(&stored).expect("the test's joint has a stored form");
    let entity = world.spawn();
    (registry.get_by_name("Joint3D").unwrap().deserialize_fn)(world, entity, &value)?;
    Ok(entity)
}

fn save(world: &World, registry: &NodeComponentRegistry, entity: Entity) -> acacia_binary::Table {
    let serialize = registry.get_by_name("Joint3D").unwrap().serialize_fn.clone().unwrap();
    serialize(world, entity).unwrap().unwrap().as_table().unwrap().clone()
}

#[test]
fn a_joint_loads_and_saves_its_bodies_as_node_ids() {
    let (mut world, registry) = world_and_registry();
    let body_a = world.spawn();
    let body_b = world.spawn();
    let id_a = world.assign_id(body_a);
    let id_b = world.assign_id(body_b);

    let stored = json!({
        "kind": "Prismatic",
        "body_a": id_a.to_string(),
        "body_b": id_b.to_string(),
        "anchor_a": [0.5, 0.0, 0.0],
        "axis": [0.0, 0.0, 1.0],
        "limits": { "min": -1.0, "max": 2.0 },
        "motor": { "target_velocity": 3.0 },
        "break_force": 40.0,
        "enable_collision": true,
    });
    let entity = load(&mut world, &registry, stored).unwrap();

    let expected = Joint3D::default()
        .with_body_a(body_a)
        .with_body_b(body_b)
        .with_kind(JointKind3D::Prismatic {
            axis: Vector3::UNIT_Z,
            limits: Some((-1.0, 2.0)),
            motor: Some(JointMotor {
                target_velocity: 3.0,
                ..JointMotor::default()
            }),
        })
        .with_anchor_a(Vector3::new(0.5, 0.0, 0.0))
        .with_break_force(Some(40.0))
        .with_enable_collision(true);
    assert_eq!(*world.get_component::<Joint3D>(entity).unwrap(), expected);

    let saved = save(&world, &registry, entity);
    assert_eq!(saved.get("body_a").unwrap().as_str(), Some(id_a.to_string().as_str()));
    assert_eq!(saved.get("body_b").unwrap().as_str(), Some(id_b.to_string().as_str()));
    assert!(
        !saved.contains_key("break_torque"),
        "an unset limit is not stored: {saved:?}"
    );
    assert!(!saved.contains_key("broken"), "only the physics step breaks a joint");

    let again = world.spawn();
    (registry.get_by_name("Joint3D").unwrap().deserialize_fn)(&mut world, again, &acacia_binary::Value::Table(saved))
        .unwrap();
    assert_eq!(*world.get_component::<Joint3D>(again).unwrap(), expected);
}

/// The editor adds a joint from this table and changes its kind before any of
/// the kind's values is set, so every kind loads from its name alone.
#[test]
fn every_offered_kind_loads_without_its_values() {
    let (mut world, registry) = world_and_registry();
    let descriptor = registry.get_by_name("Joint3D").unwrap();
    let default = descriptor.default_fn.clone().unwrap()().unwrap();
    assert_eq!(default.get("kind").and_then(|kind| kind.as_str()), Some("Fixed"));
    assert_eq!(default.get("body_a").and_then(|body| body.as_str()), Some(""));

    let acacia_api_desc::FieldType::Enum { variants, .. } = &descriptor
        .component_descriptor
        .fields
        .iter()
        .find(|field| field.name == "kind")
        .unwrap()
        .ty
    else {
        panic!("a joint's kind is an enum");
    };
    assert_eq!(variants.len(), 6);
    for kind in variants {
        let entity = load(&mut world, &registry, json!({ "kind": kind })).unwrap();
        let joint = world.get_component::<Joint3D>(entity).unwrap().clone();
        assert_eq!(joint.body_a(), Entity::PLACEHOLDER);
        assert!(format!("{:?}", joint.kind()).starts_with(kind.as_str()), "{kind}");
        if let JointKind3D::Prismatic { axis, limits, motor } = joint.kind() {
            assert_eq!((*axis, *limits, *motor), (Vector3::UNIT_Y, None, None));
        }
    }
}

/// A component added by name alone stores an empty table.
#[test]
fn a_joint_that_names_no_kind_is_fixed() {
    let (mut world, registry) = world_and_registry();
    for stored in [json!({}), json!({ "enable_collision": true })] {
        let entity = load(&mut world, &registry, stored).unwrap();
        let joint = world.get_component::<Joint3D>(entity).unwrap();
        assert_eq!(*joint.kind(), JointKind3D::Fixed);
    }
}

/// The value a field shows while its node stores none is the one the joint
/// then runs with.
#[test]
fn declared_defaults_are_the_values_a_joint_loads_with() {
    let (mut world, registry) = world_and_registry();
    let entity = load(&mut world, &registry, json!({ "kind": "Spring" })).unwrap();
    let saved = save(&world, &registry, entity);
    let fields = &registry.get_by_name("Joint3D").unwrap().component_descriptor.fields;
    for name in ["rest_length", "stiffness", "damping"] {
        let declared = fields
            .iter()
            .find(|field| field.name == name)
            .and_then(|field| field.default_value.as_ref())
            .and_then(|value| value.0.as_f64());
        assert!(declared.is_some(), "{name} declares its default");
        assert_eq!(saved.get(name).and_then(|value| value.as_float()), declared, "{name}");
    }
}

#[test]
fn values_the_solver_cannot_use_are_refused() {
    let (mut world, registry) = world_and_registry();
    let unknown_node = "6f1f7a54-7c0a-4f0e-9a43-0d9b5a1c2e3f";
    // 1e39 is past the largest `f32`, so it reads as infinity.
    for (stored, message) in [
        (json!({ "kind": "Prismatic", "axis": [0.0, 0.0, 0.0] }), "axis"),
        (json!({ "kind": "Fixed", "anchor_a": [1e39, 0.0, 0.0] }), "anchor"),
        (json!({ "kind": "Fixed", "break_force": -1.0 }), "force"),
        (json!({ "kind": "Revolute", "limits": { "min": 1e39 } }), "finite"),
        (
            json!({ "kind": "Revolute", "motor": { "stiffness": -1.0 } }),
            "stiffness",
        ),
        (json!({ "kind": "Weld" }), "Weld"),
        (json!({ "limits": { "min": 0.0 } }), "kind"),
        (json!({ "kind": "Fixed", "body_a": unknown_node }), "does not resolve"),
    ] {
        let error = load(&mut world, &registry, stored.clone()).unwrap_err().to_string();
        assert!(error.contains(message), "{stored}: {error}");
    }
}
