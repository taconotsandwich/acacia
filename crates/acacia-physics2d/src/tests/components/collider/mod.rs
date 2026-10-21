use super::*;

#[test]
fn collider_constructors() {
    assert!(
        matches!(Collider2D::circle(1.5), Collider2D::Circle { radius } if (radius - 1.5).abs() < f32::EPSILON)
    );
    assert!(
        matches!(Collider2D::rect(Vec2::new(2.0, 3.0)), Collider2D::Box { half_extents } if half_extents == Vec2::new(2.0, 3.0))
    );
}

#[test]
fn collider_2d_capsule_constructor() {
    assert!(matches!(
        Collider2D::capsule(0.5, 0.25),
        Collider2D::Capsule { half_height, radius }
            if (half_height - 0.5).abs() < f32::EPSILON
                && (radius - 0.25).abs() < f32::EPSILON
    ));
}

#[test]
fn collider_2d_polygon_constructor() {
    let verts = vec![
        Vec2::new(0.0, 0.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(0.0, 1.0),
    ];
    let c = Collider2D::polygon(verts.clone());
    assert!(matches!(c, Collider2D::Polygon { vertices } if vertices == verts));
}

#[test]
fn collider_2d_edge_constructor() {
    let points = vec![
        Vec2::new(-1.0, 0.0),
        Vec2::new(0.0, 1.0),
        Vec2::new(1.0, 0.0),
    ];
    let c = Collider2D::edge(points.clone());
    assert!(matches!(c, Collider2D::Edge { points: p } if p == points));
}

#[test]
fn edge_collider_needs_two_points() {
    assert_eq!(Collider2D::EDGE_MIN_POINTS, 2);
    assert!(!Collider2D::is_valid_edge(&[]));
    assert!(!Collider2D::is_valid_edge(&[Vec2::ZERO]));
    assert!(Collider2D::is_valid_edge(&[Vec2::ZERO, Vec2::X]));
    assert!(Collider2D::is_valid_edge(&[Vec2::ZERO, Vec2::X, Vec2::ONE]));
    assert!(!Collider2D::is_valid_edge(&[
        Vec2::ZERO,
        Vec2::new(f32::NAN, 0.0)
    ]));
    assert!(!Collider2D::is_valid_edge(&[
        Vec2::ZERO,
        Vec2::X,
        Vec2::new(0.0, f32::INFINITY)
    ]));
}

#[test]
fn collider_props_defaults() {
    let p = ColliderProps2D::default();
    assert_eq!(p.offset, Vec2::ZERO);
    assert!(!p.is_trigger);
    assert_eq!(p.material, PhysicsMaterial2D::default());
    assert_eq!(p.density, 1.0);
    assert_eq!(p.contact_skin, 0.0);
}

#[test]
fn collider_serde_round_trip() {
    let cases = vec![
        Collider2D::circle(0.5),
        Collider2D::rect(Vec2::new(1.0, 2.0)),
    ];
    for c in cases {
        let v = acacia_binary::to_value(&c).expect("serialize");
        let back: Collider2D = acacia_binary::from_value(v).expect("deserialize");
        assert_eq!(c, back);
    }
}

#[test]
fn collider_2d_serde_round_trip_extended() {
    let cases = vec![
        Collider2D::circle(0.5),
        Collider2D::rect(Vec2::new(1.0, 2.0)),
        Collider2D::capsule(0.4, 0.2),
        Collider2D::polygon(vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 1.0),
        ]),
        Collider2D::edge(vec![
            Vec2::new(-1.0, 0.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(1.0, 0.0),
        ]),
    ];
    for c in cases {
        let v = acacia_binary::to_value(&c).expect("serialize");
        let back: Collider2D = acacia_binary::from_value(v).expect("deserialize");
        assert_eq!(c, back);
    }
}

#[test]
fn collider_props_serde_round_trip() {
    let p = ColliderProps2D {
        filter: acacia_ecs::CollisionFilter::default(),
        offset: Vec2::new(1.0, 2.0),
        is_trigger: true,
        material: PhysicsMaterial2D {
            friction: 0.7,
            restitution: 0.4,
            friction_combine: super::super::material::CombineMode2D::Maximum,
            restitution_combine: super::super::material::CombineMode2D::Multiply,
        },
        density: 2.5,
        contact_skin: 0.01,
    };
    let v = acacia_binary::to_value(p).expect("serialize");
    let back: ColliderProps2D = acacia_binary::from_value(v).expect("deserialize");
    assert_eq!(p, back);
}

#[test]
fn collider_serde_uses_shape_tag() {
    let s = serde_json::to_string(&Collider2D::circle(0.5)).unwrap();
    assert!(s.contains("\"shape\":\"circle\""));
    let s = serde_json::to_string(&Collider2D::rect(Vec2::new(1.0, 2.0))).unwrap();
    assert!(s.contains("\"shape\":\"box\""));
    let s = serde_json::to_string(&Collider2D::capsule(0.5, 0.25)).unwrap();
    assert!(s.contains("\"shape\":\"capsule\""));
    let s = serde_json::to_string(&Collider2D::polygon(vec![
        Vec2::new(0.0, 0.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(0.0, 1.0),
    ]))
    .unwrap();
    assert!(s.contains("\"shape\":\"polygon\""));
    let s = serde_json::to_string(&Collider2D::edge(vec![Vec2::ZERO, Vec2::ONE])).unwrap();
    assert!(s.contains("\"shape\":\"edge\""));
}

#[test]
fn collider_component_name() {
    assert_eq!(Collider2D::name(), "Collider2D");
}

#[test]
fn collider_props_component_name() {
    assert_eq!(ColliderProps2D::name(), "ColliderProps2D");
}
