use super::*;

#[test]
fn default_values() {
    let cc = CharacterController2D::default();
    assert!(
        matches!(cc.shape, CharacterShape2D::Capsule { half_height, radius } if (half_height - 0.5).abs() < 1e-6 && (radius - 0.3).abs() < 1e-6)
    );
    assert!((cc.skin_width - 0.02).abs() < 1e-6);
    assert!((cc.slope_limit - std::f32::consts::FRAC_PI_4).abs() < 1e-6);
    assert!((cc.step_height - 0.3).abs() < 1e-6);
    assert!((cc.snap_to_ground - 0.1).abs() < 1e-6);
    assert_eq!(cc.layers, u32::MAX);
    assert_eq!(cc.max_iterations, 4);
    assert!(!cc.is_grounded);
    assert_eq!(cc.ground_normal, Vec2::ZERO);
    assert_eq!(cc.velocity, Vec2::ZERO);
    assert!(cc.ground_entity.is_none());
}

#[test]
fn serde_round_trip_skips_runtime_state() {
    let cc = CharacterController2D {
        is_grounded: true,
        ground_normal: Vec2::Y,
        velocity: Vec2::new(1.0, 2.0),
        ground_entity: Some(Entity::new(42, 1)),
        ..CharacterController2D::default()
    };

    let json = serde_json::to_string(&cc).unwrap();
    let deserialized: CharacterController2D = serde_json::from_str(&json).unwrap();

    assert_eq!(deserialized.shape, cc.shape);
    assert_eq!(deserialized.skin_width, cc.skin_width);
    assert_eq!(deserialized.slope_limit, cc.slope_limit);
    assert_eq!(deserialized.step_height, cc.step_height);
    assert_eq!(deserialized.snap_to_ground, cc.snap_to_ground);
    assert_eq!(deserialized.layers, cc.layers);
    assert_eq!(deserialized.max_iterations, cc.max_iterations);

    assert!(!deserialized.is_grounded);
    assert_eq!(deserialized.ground_normal, Vec2::ZERO);
    assert_eq!(deserialized.velocity, Vec2::ZERO);
    assert!(deserialized.ground_entity.is_none());
}

#[test]
fn collision_flags_operations() {
    let mut flags = CollisionFlags2D::NONE;
    assert!(!flags.contains(CollisionFlags2D::BELOW));

    flags |= CollisionFlags2D::BELOW;
    assert!(flags.contains(CollisionFlags2D::BELOW));
    assert!(!flags.contains(CollisionFlags2D::SIDES));

    flags |= CollisionFlags2D::SIDES;
    assert!(flags.contains(CollisionFlags2D::BELOW));
    assert!(flags.contains(CollisionFlags2D::SIDES));
    assert!(!flags.contains(CollisionFlags2D::ABOVE));

    let combined = CollisionFlags2D::SIDES | CollisionFlags2D::ABOVE;
    assert!(combined.contains(CollisionFlags2D::SIDES));
    assert!(combined.contains(CollisionFlags2D::ABOVE));
    assert!(!combined.contains(CollisionFlags2D::BELOW));
}

#[test]
fn collision_flags_bits() {
    assert_eq!(CollisionFlags2D::NONE.bits(), 0);
    assert_eq!(CollisionFlags2D::SIDES.bits(), 1);
    assert_eq!(CollisionFlags2D::ABOVE.bits(), 2);
    assert_eq!(CollisionFlags2D::BELOW.bits(), 4);
}

#[test]
fn character_shape_variants() {
    let capsule = CharacterShape2D::Capsule {
        half_height: 1.0,
        radius: 0.5,
    };
    assert!(matches!(capsule, CharacterShape2D::Capsule { .. }));

    let box_shape = CharacterShape2D::Box {
        half_extents: Vec2::ONE,
    };
    assert!(matches!(box_shape, CharacterShape2D::Box { .. }));
}

#[test]
fn component_name() {
    assert_eq!(CharacterController2D::name(), "CharacterController2D");
}
