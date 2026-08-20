use super::*;

#[test]
fn rigidbody_defaults_match_spec() {
    let rb = Rigidbody2D::default();
    assert_eq!(rb.body_type, BodyType2D::Dynamic);
    assert_eq!(rb.gravity_scale, 1.0);
    assert_eq!(rb.linear_damping, 0.0);
    assert_eq!(rb.angular_damping, 0.05);
    assert!(!rb.freeze_rotation);
    assert_eq!(rb.freeze_position, BVec2::FALSE);
    assert!(!rb.ccd_enabled);
    assert!(rb.mass_override.is_none());
    assert_eq!(rb.world, WorldId2D(0));
    assert_eq!(rb.interpolation, Interpolation2D::None);
}

#[test]
fn body_type_default_is_dynamic() {
    assert_eq!(BodyType2D::default(), BodyType2D::Dynamic);
}

#[test]
fn rigidbody_serde_round_trip() {
    let rb = Rigidbody2D {
        body_type: BodyType2D::Kinematic,
        gravity_scale: 0.5,
        linear_damping: 0.1,
        angular_damping: 0.2,
        freeze_rotation: true,
        freeze_position: BVec2::new(false, true),
        ccd_enabled: true,
        mass_override: Some(10.0),
        world: WorldId2D(7),
        interpolation: Interpolation2D::Interpolate,
    };
    let json = serde_json::to_string(&rb).unwrap();
    let decoded: Rigidbody2D = serde_json::from_str(&json).unwrap();
    assert_eq!(rb, decoded);
}

#[test]
fn rigidbody_component_name() {
    assert_eq!(Rigidbody2D::name(), "Rigidbody2D");
}

#[test]
fn body_type_serializes_lowercase() {
    let s = serde_json::to_string(&BodyType2D::Dynamic).unwrap();
    assert_eq!(s, "\"dynamic\"");
    let s = serde_json::to_string(&BodyType2D::Kinematic).unwrap();
    assert_eq!(s, "\"kinematic\"");
    let s = serde_json::to_string(&BodyType2D::Static).unwrap();
    assert_eq!(s, "\"static\"");
}

#[test]
fn interpolation_serializes_lowercase() {
    let s = serde_json::to_string(&Interpolation2D::None).unwrap();
    assert_eq!(s, "\"none\"");
    let s = serde_json::to_string(&Interpolation2D::Interpolate).unwrap();
    assert_eq!(s, "\"interpolate\"");
}

#[test]
fn world2d_id_serializes_as_transparent_int() {
    let s = serde_json::to_string(&WorldId2D(42)).unwrap();
    assert_eq!(s, "42");
}
