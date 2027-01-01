//! Each setter keeps what it accepts and leaves the component as it was when it
//! refuses a value.

use super::*;
use crate::engine::{check_limits, check_motor};

type TestCollider = Collider<Vector3, f32>;
type TestJoint = Joint<Vector3, f32>;
type Controller = CharacterController<Vector3>;

const NOT_FINITE: [f32; 3] = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];

#[test]
fn collider_setters_refuse_values_out_of_range() {
    let mut collider = TestCollider::default();
    for value in [-0.1, 1.1, f32::NAN] {
        assert!(matches!(
            collider.set_friction(value),
            Err(ColliderError::InvalidFriction(_))
        ));
        assert!(matches!(
            collider.set_restitution(value),
            Err(ColliderError::InvalidRestitution(_))
        ));
    }
    for value in NOT_FINITE.into_iter().chain([0.0, -1.0]) {
        assert!(matches!(
            collider.set_density(value),
            Err(ColliderError::InvalidDensity(_))
        ));
    }
    for value in NOT_FINITE.into_iter().chain([-0.1]) {
        assert!(matches!(
            collider.set_contact_skin(value),
            Err(ColliderError::InvalidContactSkin(_))
        ));
    }
    assert_eq!(
        collider.set_offset(Vector3::new(0.0, f32::NAN, 0.0)),
        Err(ColliderError::InvalidOffset)
    );
    assert!(matches!(collider.set_shape(-1.0), Err(ColliderError::InvalidShape(_))));
    assert_eq!(collider, TestCollider::default());
}

#[test]
fn joint_setters_refuse_values_out_of_range() {
    let mut joint = TestJoint::default();
    let broken = Vector3::new(f32::INFINITY, 0.0, 0.0);
    assert!(matches!(joint.set_anchor_a(broken), Err(JointError::InvalidAnchor(_))));
    assert!(matches!(joint.set_anchor_b(broken), Err(JointError::InvalidAnchor(_))));
    for value in NOT_FINITE.into_iter().chain([-1.0]) {
        assert!(matches!(
            joint.set_break_force(Some(value)),
            Err(JointError::InvalidBreakForce(_))
        ));
        assert!(matches!(
            joint.set_break_torque(Some(value)),
            Err(JointError::InvalidBreakTorque(_))
        ));
    }
    assert!(matches!(joint.set_kind(-1.0), Err(JointError::InvalidKind(_))));
    assert_eq!(joint, TestJoint::default());
}

#[test]
fn joint_limits_and_motors_are_checked() {
    assert!(check_limits(None).is_ok());
    assert!(check_limits(Some((-1.0, -1.0))).is_ok());
    assert!(check_limits(Some((1.0, -1.0))).is_err());
    assert!(check_limits(Some((f32::NEG_INFINITY, 0.0))).is_err());
    assert!(check_limits(Some((0.0, f32::NAN))).is_err());

    assert!(check_motor(None).is_ok());
    assert!(check_motor(Some(&JointMotor::default())).is_ok());
    assert!(check_motor(Some(&JointMotor::default().with_max_force(-1.0))).is_err());
    assert!(check_motor(Some(&JointMotor::default().with_target_velocity(f32::NAN))).is_err());
}

#[test]
fn character_setters_write_what_the_getters_read() {
    let shape = CharacterShape::Box {
        half_extents: Vector3::ONE,
    };
    let controller = Controller::default()
        .with_shape(shape.clone())
        .and_then(|controller| controller.with_skin_width(0.05))
        .and_then(|controller| controller.with_slope_limit(0.0))
        .and_then(|controller| controller.with_step_height(0.0))
        .and_then(|controller| controller.with_snap_to_ground(0.0))
        .and_then(|controller| controller.with_max_iterations(1))
        .unwrap()
        .with_layers(PhysicsLayerMask::new(6));
    assert_eq!(controller.shape(), &shape);
    assert_eq!(controller.skin_width(), 0.05);
    assert_eq!(controller.slope_limit(), 0.0);
    assert_eq!(controller.step_height(), 0.0);
    assert_eq!(controller.snap_to_ground(), 0.0);
    assert_eq!(controller.max_iterations(), 1);
    assert_eq!(controller.layers(), PhysicsLayerMask::new(6));
}

#[test]
fn character_setters_refuse_values_out_of_range() {
    let mut controller = Controller::default();
    let shapes = [
        CharacterShape::Capsule {
            half_height: -0.1,
            radius: 1.0,
        },
        CharacterShape::Capsule {
            half_height: 0.5,
            radius: 0.0,
        },
        CharacterShape::Box {
            half_extents: Vector3::new(1.0, 0.0, 1.0),
        },
    ];
    for shape in shapes {
        assert!(matches!(
            controller.set_shape(shape),
            Err(CharacterControllerError::InvalidShape(_))
        ));
    }
    for value in NOT_FINITE.into_iter().chain([0.0, -1.0]) {
        assert!(matches!(
            controller.set_skin_width(value),
            Err(CharacterControllerError::InvalidSkinWidth(_))
        ));
    }
    for value in NOT_FINITE.into_iter().chain([-1.0]) {
        assert!(matches!(
            controller.set_slope_limit(value),
            Err(CharacterControllerError::InvalidSlopeLimit(_))
        ));
        assert!(matches!(
            controller.set_step_height(value),
            Err(CharacterControllerError::InvalidStepHeight(_))
        ));
        assert!(matches!(
            controller.set_snap_to_ground(value),
            Err(CharacterControllerError::InvalidSnapToGround(_))
        ));
    }
    assert_eq!(
        controller.set_max_iterations(0),
        Err(CharacterControllerError::InvalidMaxIterations)
    );
    assert_eq!(controller, Controller::default());
}
