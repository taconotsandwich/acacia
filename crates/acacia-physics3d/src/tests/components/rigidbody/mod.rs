use super::*;
use acacia_core::BodyType;

#[test]
fn rigidbody_defaults() {
    let rb = Rigidbody3D::default();
    assert_eq!(rb.body_type(), BodyType::Dynamic);
    assert_eq!(rb.gravity_scale(), 1.0);
    assert_eq!(rb.linear_damping(), 0.0);
    assert_eq!(rb.angular_damping(), 0.05);
    assert_eq!(rb.freeze_rotation(), BVec3::FALSE);
    assert_eq!(rb.freeze_position(), BVec3::FALSE);
    assert!(!rb.ccd_enabled());
    assert!(rb.mass_override().is_none());
}

#[test]
fn rigidbody_serde_round_trip() {
    let rb = Rigidbody3D::default()
        .with_body_type(BodyType::Kinematic)
        .with_gravity_scale(0.5)
        .unwrap()
        .with_linear_damping(0.1)
        .unwrap()
        .with_angular_damping(0.2)
        .unwrap()
        .with_freeze_rotation(BVec3::new(true, false, true))
        .with_freeze_position(BVec3::new(false, true, false))
        .with_ccd_enabled(true)
        .with_mass_override(Some(10.0))
        .unwrap();
    let json = serde_json::to_string(&rb).unwrap();
    let deserialized: Rigidbody3D = serde_json::from_str(&json).unwrap();
    assert_eq!(rb, deserialized);
}

#[test]
fn component_name() {
    assert_eq!(Rigidbody3D::name(), "Rigidbody3D");
}

#[test]
fn a_setting_out_of_range_is_refused_and_leaves_the_body_as_it_was() {
    let mut body = Rigidbody3D::default();
    let start = body;
    assert!(body.set_gravity_scale(-1.0).is_err());
    assert!(body.set_linear_damping(-0.1).is_err());
    assert!(body.set_angular_damping(f32::INFINITY).is_err());
    assert!(body.set_mass_override(Some(0.0)).is_err());
    assert_eq!(body, start);
    body.set_gravity_scale(0.0).expect("a body may float");
    assert_eq!(body.gravity_scale(), 0.0);
}
