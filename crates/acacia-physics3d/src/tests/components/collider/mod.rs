use super::*;
use acacia_ecs::Component;

#[test]
fn a_collider_starts_as_a_unit_box() {
    let collider = Collider3D::default();
    assert_eq!(
        collider.shape(),
        &ColliderShape3D::Box {
            half_extents: Vector3::splat(0.5)
        }
    );
    assert_eq!(collider.offset(), Vector3::ZERO);
    assert!(!collider.is_trigger());
    assert_eq!(collider.density(), 1.0);
    assert_eq!(collider.contact_skin(), 0.0);
}

#[test]
fn collider_component_name() {
    assert_eq!(Collider3D::name(), "Collider3D");
}

#[test]
fn collider_serde_round_trip() {
    let c = Collider3D::default()
        .with_shape(ColliderShape3D::Capsule {
            half_height: 0.5,
            radius: 0.25,
        })
        .unwrap()
        .with_is_trigger(true);
    let json = serde_json::to_string(&c).unwrap();
    let deserialized: Collider3D = serde_json::from_str(&json).unwrap();
    assert_eq!(c, deserialized);
}

#[test]
fn collider_mesh_serde_round_trip() {
    let c = Collider3D::default()
        .with_shape(ColliderShape3D::Mesh {
            vertices: vec![
                Vector3::new(1.0, 2.0, 3.0),
                Vector3::new(4.0, 5.0, 6.0),
                Vector3::new(7.0, 8.0, 9.0),
            ],
            indices: vec![[0, 1, 2]],
        })
        .unwrap();
    let json = serde_json::to_string(&c).unwrap();
    let deserialized: Collider3D = serde_json::from_str(&json).unwrap();
    assert_eq!(c, deserialized);
}

#[test]
fn collider_toml_round_trip() {
    let shapes = vec![
        ColliderShape3D::Sphere { radius: 1.0 },
        ColliderShape3D::Box {
            half_extents: Vector3::new(0.5, 1.0, 1.5),
        },
        ColliderShape3D::Capsule {
            half_height: 0.5,
            radius: 0.25,
        },
        ColliderShape3D::Cylinder {
            half_height: 1.0,
            radius: 0.5,
        },
        ColliderShape3D::Cone {
            half_height: 0.75,
            radius: 0.3,
        },
        ColliderShape3D::ConvexHull {
            points: vec![Vector3::ZERO, Vector3::UNIT_X, Vector3::UNIT_Y, Vector3::UNIT_Z],
        },
    ];
    for shape in shapes {
        let c = Collider3D::default()
            .with_shape(shape)
            .unwrap()
            .with_friction(0.25)
            .unwrap();
        let value = acacia_binary::to_value(&c).expect("serialize to toml");
        let back: Collider3D = acacia_binary::from_value(value).expect("deserialize from toml");
        assert_eq!(c, back);
    }
}

#[test]
fn collider_heightfield_serde_round_trip() {
    let c = Collider3D::default()
        .with_shape(ColliderShape3D::Heightfield {
            heights: vec![vec![0.0, 1.0, 2.0], vec![3.0, 4.0, 5.0]],
            scale: Vector3::new(10.0, 1.0, 10.0),
        })
        .unwrap();
    let json = serde_json::to_string(&c).unwrap();
    let deserialized: Collider3D = serde_json::from_str(&json).unwrap();
    assert_eq!(c, deserialized);
}

#[test]
fn a_stored_collider_reads_its_shape_from_the_shape_table() {
    let c: Collider3D = serde_json::from_str(r#"{"shape":{"type":"Sphere","radius":2.0},"friction":0.1}"#).unwrap();
    assert_eq!(c.shape(), &ColliderShape3D::Sphere { radius: 2.0 });
    assert_eq!(c.friction(), 0.1);
    assert_eq!(c.density(), 1.0);
}

#[test]
fn a_shape_out_of_range_is_refused_and_leaves_the_collider_as_it_was() {
    let mut collider = Collider3D::default();
    let start = collider.clone();
    for shape in [
        ColliderShape3D::Sphere { radius: 0.0 },
        ColliderShape3D::Sphere { radius: f32::NAN },
        ColliderShape3D::Box {
            half_extents: Vector3::ZERO,
        },
        ColliderShape3D::Capsule {
            half_height: -0.1,
            radius: 1.0,
        },
        ColliderShape3D::Cylinder {
            half_height: 0.0,
            radius: 1.0,
        },
        ColliderShape3D::ConvexHull { points: Vec::new() },
        ColliderShape3D::Mesh {
            vertices: vec![Vector3::ZERO; 3],
            indices: vec![[0, 1, 3]],
        },
    ] {
        assert!(
            matches!(
                collider.set_shape(shape.clone()),
                Err(acacia_physics_core::ColliderError::InvalidShape(_))
            ),
            "{shape:?}"
        );
    }
    assert_eq!(collider, start);
    let line = ColliderShape3D::Capsule {
        half_height: 0.0,
        radius: 1.0,
    };
    collider
        .set_shape(line.clone())
        .expect("a capsule without a straight part is a ball");
    assert_eq!(collider.shape(), &line);
}
