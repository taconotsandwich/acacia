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

#[test]
fn a_kind_out_of_range_is_refused_and_leaves_the_joint_as_it_was() {
    let mut joint = Joint3D::default();
    let start = joint.clone();
    for kind in [
        JointKind3D::Revolute {
            axis: Vector3::UNIT_Y,
            limits: Some((1.0, -1.0)),
            motor: None,
        },
        JointKind3D::Prismatic {
            axis: Vector3::ZERO,
            limits: None,
            motor: None,
        },
        JointKind3D::Rope {
            min_distance: 2.0,
            max_distance: 1.0,
        },
        JointKind3D::Spherical {
            swing_limit: Some(-1.0),
            twist_limits: None,
        },
        JointKind3D::Spring {
            rest_length: 1.0,
            stiffness: -1.0,
            damping: 0.0,
        },
    ] {
        assert!(
            matches!(
                joint.set_kind(kind.clone()),
                Err(acacia_physics_core::JointError::InvalidKind(_))
            ),
            "{kind:?}"
        );
    }
    assert_eq!(joint, start);
}
