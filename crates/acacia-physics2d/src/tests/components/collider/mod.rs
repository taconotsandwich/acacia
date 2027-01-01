use super::*;
use acacia_ecs::Component;

#[test]
fn a_collider_starts_as_a_unit_box() {
    let collider = Collider2D::default();
    assert_eq!(
        collider.shape(),
        &ColliderShape2D::Box {
            half_extents: Vector2::splat(0.5)
        }
    );
    assert_eq!(collider.offset(), Vector2::ZERO);
    assert!(!collider.is_trigger());
    assert_eq!(collider.density(), 1.0);
    assert_eq!(collider.contact_skin(), 0.0);
}

#[test]
fn collider_serde_round_trip() {
    let shapes = vec![
        ColliderShape2D::Circle { radius: 0.5 },
        ColliderShape2D::Box {
            half_extents: Vector2::new(1.0, 2.0),
        },
        ColliderShape2D::Capsule {
            half_height: 0.4,
            radius: 0.2,
        },
        ColliderShape2D::Polygon {
            vertices: vec![Vector2::new(0.0, 0.0), Vector2::new(1.0, 0.0), Vector2::new(0.0, 1.0)],
        },
        ColliderShape2D::Edge {
            points: vec![Vector2::new(-1.0, 0.0), Vector2::new(0.0, 1.0), Vector2::new(1.0, 0.0)],
        },
    ];
    for shape in shapes {
        let c = Collider2D::default()
            .with_shape(shape)
            .unwrap()
            .with_offset(Vector2::new(1.0, 2.0))
            .unwrap()
            .with_is_trigger(true)
            .with_friction(0.7)
            .unwrap()
            .with_restitution(0.4)
            .unwrap()
            .with_friction_combine(acacia_core::CombineMode::Maximum)
            .with_restitution_combine(acacia_core::CombineMode::Multiply)
            .with_density(2.5)
            .unwrap()
            .with_contact_skin(0.01)
            .unwrap();
        let v = acacia_binary::to_value(&c).expect("serialize");
        let back: Collider2D = acacia_binary::from_value(v).expect("deserialize");
        assert_eq!(c, back);
    }
}

#[test]
fn collider_shape_serde_uses_type_tag() {
    let cases = [
        (ColliderShape2D::Circle { radius: 0.5 }, "Circle"),
        (
            ColliderShape2D::Box {
                half_extents: Vector2::new(1.0, 2.0),
            },
            "Box",
        ),
        (
            ColliderShape2D::Capsule {
                half_height: 0.5,
                radius: 0.25,
            },
            "Capsule",
        ),
        (
            ColliderShape2D::Polygon {
                vertices: vec![Vector2::new(0.0, 0.0), Vector2::new(1.0, 0.0), Vector2::new(0.0, 1.0)],
            },
            "Polygon",
        ),
        (
            ColliderShape2D::Edge {
                points: vec![Vector2::ZERO, Vector2::ONE],
            },
            "Edge",
        ),
    ];
    for (shape, tag) in cases {
        let s = serde_json::to_string(&shape).unwrap();
        assert!(s.contains(&format!("\"type\":\"{tag}\"")), "{s}");
    }
}

#[test]
fn collider_component_name() {
    assert_eq!(Collider2D::name(), "Collider2D");
}

#[test]
fn a_shape_out_of_range_is_refused_and_leaves_the_collider_as_it_was() {
    let mut collider = Collider2D::default();
    let start = collider.clone();
    for shape in [
        ColliderShape2D::Circle { radius: 0.0 },
        ColliderShape2D::Circle { radius: f32::NAN },
        ColliderShape2D::Box {
            half_extents: Vector2::ZERO,
        },
        ColliderShape2D::Capsule {
            half_height: -0.1,
            radius: 1.0,
        },
        ColliderShape2D::Polygon {
            vertices: vec![Vector2::ZERO, Vector2::UNIT_X],
        },
        ColliderShape2D::Edge {
            points: vec![Vector2::ZERO],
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
    let line = ColliderShape2D::Capsule {
        half_height: 0.0,
        radius: 1.0,
    };
    collider
        .set_shape(line.clone())
        .expect("a capsule without a straight part is a ball");
    assert_eq!(collider.shape(), &line);
}
