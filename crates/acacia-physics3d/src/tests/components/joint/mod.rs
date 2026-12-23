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
fn joint_kind_default_is_fixed() {
    assert_eq!(JointKind3D::default(), JointKind3D::Fixed);
    assert_eq!(Joint3D::default().kind(), &JointKind3D::Fixed);
}

#[test]
fn joint_component_name() {
    assert_eq!(Joint3D::name(), "Joint3D");
}
