use super::*;
use acacia_core::BodyType;

#[test]
fn rigidbody_defaults_match_spec() {
    let rb = Rigidbody2D::default();
    assert_eq!(rb.body_type(), BodyType::Dynamic);
    assert_eq!(rb.gravity_scale(), 1.0);
    assert_eq!(rb.linear_damping(), 0.0);
    assert_eq!(rb.angular_damping(), 0.05);
    assert!(!rb.freeze_rotation());
    assert_eq!(rb.freeze_position(), BVec2::FALSE);
    assert!(!rb.ccd_enabled());
    assert!(rb.mass_override().is_none());
    assert_eq!(rb.world_id(), 0);
    assert_eq!(rb.interpolation(), Interpolation::None);
}

#[test]
fn rigidbody_serde_round_trip() {
    let rb = Rigidbody2D::default()
        .with_body_type(BodyType::Kinematic)
        .with_gravity_scale(0.5)
        .unwrap()
        .with_linear_damping(0.1)
        .unwrap()
        .with_angular_damping(0.2)
        .unwrap()
        .with_freeze_rotation(true)
        .with_freeze_position(BVec2::new(false, true))
        .with_ccd_enabled(true)
        .with_mass_override(Some(10.0))
        .unwrap()
        .with_world_id(7)
        .with_interpolation(Interpolation::Interpolate);
    let json = serde_json::to_string(&rb).unwrap();
    let decoded: Rigidbody2D = serde_json::from_str(&json).unwrap();
    assert_eq!(rb, decoded);
}

#[test]
fn rigidbody_component_name() {
    assert_eq!(Rigidbody2D::name(), "Rigidbody2D");
}

#[test]
fn interpolation_serializes_lowercase() {
    let s = serde_json::to_string(&Interpolation::None).unwrap();
    assert_eq!(s, "\"none\"");
    let s = serde_json::to_string(&Interpolation::Interpolate).unwrap();
    assert_eq!(s, "\"interpolate\"");
}

#[test]
fn world2d_id_serializes_as_transparent_int() {
    let s = serde_json::to_string(&WorldId2D(42)).unwrap();
    assert_eq!(s, "42");
}

#[test]
fn a_setting_out_of_range_is_refused_and_leaves_the_body_as_it_was() {
    let mut body = Rigidbody2D::default();
    let start = body;
    assert!(body.set_gravity_scale(-1.0).is_err());
    assert!(body.set_linear_damping(-0.1).is_err());
    assert!(body.set_angular_damping(f32::INFINITY).is_err());
    assert!(body.set_mass_override(Some(0.0)).is_err());
    assert_eq!(body, start);
    body.set_gravity_scale(0.0).expect("a body may float");
    assert_eq!(body.gravity_scale(), 0.0);
}
