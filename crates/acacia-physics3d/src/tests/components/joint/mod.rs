use super::*;
use acacia_ecs::Component;

#[test]
fn joint_motor_defaults() {
    let motor = acacia_physics_core::JointMotor::default();
    assert_eq!(motor.target_velocity, 0.0);
    assert_eq!(motor.target_position, 0.0);
    assert_eq!(motor.stiffness, 0.0);
    assert_eq!(motor.damping, 0.0);
    assert_eq!(motor.max_force, f32::MAX);
}

#[test]
fn joint_type_default_is_fixed() {
    assert_eq!(JointType3D::default(), JointType3D::Fixed);
}

#[test]
fn joint_axes_mask_bitwise() {
    let mask = JointAxesMask3D::LIN_X | JointAxesMask3D::ANG_Z;
    assert!(mask.contains(JointAxesMask3D::LIN_X));
    assert!(mask.contains(JointAxesMask3D::ANG_Z));
    assert!(!mask.contains(JointAxesMask3D::LIN_Y));
}

#[test]
fn joint_component_name() {
    assert_eq!(Joint3D::name(), "Joint3D");
}
