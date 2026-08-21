use super::*;

#[test]
fn default_values() {
    let cc = CharacterController3D::default();
    assert!(
        matches!(cc.shape, CharacterShape3D::Capsule { half_height, radius } if (half_height - 0.5).abs() < 1e-6 && (radius - 0.3).abs() < 1e-6)
    );
    assert!((cc.skin_width - 0.02).abs() < 1e-6);
    assert!((cc.slope_limit - std::f32::consts::FRAC_PI_4).abs() < 1e-6);
    assert!((cc.step_height - 0.3).abs() < 1e-6);
    assert!((cc.snap_to_ground - 0.1).abs() < 1e-6);
    assert_eq!(cc.layers, u32::MAX);
    assert_eq!(cc.max_iterations, 4);
    assert!(!cc.is_grounded);
    assert_eq!(cc.ground_normal, Vec3::ZERO);
    assert_eq!(cc.velocity, Vec3::ZERO);
    assert!(cc.ground_entity.is_none());
}

#[test]
fn serde_round_trip_skips_runtime_state() {
    let cc = CharacterController3D {
        is_grounded: true,
        ground_normal: Vec3::Y,
        velocity: Vec3::new(1.0, 2.0, 3.0),
        ground_entity: Some(Entity::new(42, 1)),
        ..CharacterController3D::default()
    };

    let json = serde_json::to_string(&cc).unwrap();
    let deserialized: CharacterController3D = serde_json::from_str(&json).unwrap();

    assert_eq!(deserialized.shape, cc.shape);
    assert_eq!(deserialized.skin_width, cc.skin_width);
    assert_eq!(deserialized.slope_limit, cc.slope_limit);
    assert_eq!(deserialized.step_height, cc.step_height);
    assert_eq!(deserialized.snap_to_ground, cc.snap_to_ground);
    assert_eq!(deserialized.layers, cc.layers);
    assert_eq!(deserialized.max_iterations, cc.max_iterations);

    assert!(!deserialized.is_grounded);
    assert_eq!(deserialized.ground_normal, Vec3::ZERO);
    assert_eq!(deserialized.velocity, Vec3::ZERO);
    assert!(deserialized.ground_entity.is_none());
}

#[test]
fn collision_flags_operations() {
    let mut flags = CollisionFlags3D::NONE;
    assert!(!flags.contains(CollisionFlags3D::BELOW));

    flags |= CollisionFlags3D::BELOW;
    assert!(flags.contains(CollisionFlags3D::BELOW));
    assert!(!flags.contains(CollisionFlags3D::SIDES));

    flags |= CollisionFlags3D::SIDES;
    assert!(flags.contains(CollisionFlags3D::BELOW));
    assert!(flags.contains(CollisionFlags3D::SIDES));
    assert!(!flags.contains(CollisionFlags3D::ABOVE));

    let combined = CollisionFlags3D::SIDES | CollisionFlags3D::ABOVE;
    assert!(combined.contains(CollisionFlags3D::SIDES));
    assert!(combined.contains(CollisionFlags3D::ABOVE));
    assert!(!combined.contains(CollisionFlags3D::BELOW));
}

#[test]
fn collision_flags_bits() {
    assert_eq!(CollisionFlags3D::NONE.bits(), 0);
    assert_eq!(CollisionFlags3D::SIDES.bits(), 1);
    assert_eq!(CollisionFlags3D::ABOVE.bits(), 2);
    assert_eq!(CollisionFlags3D::BELOW.bits(), 4);
}

#[test]
fn character_shape_variants() {
    let capsule = CharacterShape3D::Capsule {
        half_height: 1.0,
        radius: 0.5,
    };
    assert!(matches!(capsule, CharacterShape3D::Capsule { .. }));

    let box_shape = CharacterShape3D::Box {
        half_extents: Vec3::ONE,
    };
    assert!(matches!(box_shape, CharacterShape3D::Box { .. }));
}

#[test]
fn component_name() {
    assert_eq!(CharacterController3D::name(), "CharacterController3D");
}
