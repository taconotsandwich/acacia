use super::*;
use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_ecs::Component;

#[test]
fn joint_motor_2d_defaults() {
    let m = acacia_physics_core::JointMotor::default();
    assert_eq!(m.target_velocity, 0.0);
    assert_eq!(m.target_position, 0.0);
    assert_eq!(m.stiffness, 0.0);
    assert_eq!(m.damping, 0.0);
    assert_eq!(m.max_force, f32::MAX);
}

#[test]
fn joint_kind_2d_default_is_fixed() {
    assert_eq!(JointKind2D::default(), JointKind2D::Fixed);
}

#[test]
fn joint_kind_2d_serde_round_trip_distance() {
    let jt = JointKind2D::Distance { max_distance: 5.0 };
    let s = serde_json::to_string(&jt).unwrap();
    let back: JointKind2D = serde_json::from_str(&s).unwrap();
    assert_eq!(back, jt);
}

#[test]
fn joint_kind_2d_serde_round_trip_revolute_with_motor() {
    let jt = JointKind2D::Revolute {
        limits: Some((-1.0, 1.0)),
        motor: Some(
            acacia_physics_core::JointMotor::default()
                .with_target_velocity(2.0)
                .with_target_position(0.5)
                .with_stiffness(10.0)
                .with_damping(1.0)
                .with_max_force(50.0),
        ),
    };
    let s = serde_json::to_string(&jt).unwrap();
    let back: JointKind2D = serde_json::from_str(&s).unwrap();
    assert_eq!(back, jt);
}

#[test]
fn joint_kind_2d_serde_round_trip_prismatic() {
    let jt = JointKind2D::Prismatic {
        axis: Vector2::new(1.0, 0.0),
        limits: Some((0.0, 3.0)),
        motor: None,
    };
    let s = serde_json::to_string(&jt).unwrap();
    let back: JointKind2D = serde_json::from_str(&s).unwrap();
    assert_eq!(back, jt);
}

#[test]
fn joint_kind_2d_serde_round_trip_spring() {
    let jt = JointKind2D::Spring {
        rest_length: 2.0,
        stiffness: 100.0,
        damping: 5.0,
    };
    let s = serde_json::to_string(&jt).unwrap();
    let back: JointKind2D = serde_json::from_str(&s).unwrap();
    assert_eq!(back, jt);
}

#[test]
fn joint_2d_component_name() {
    assert_eq!(Joint2D::name(), "Joint2D");
}

#[test]
fn joint_2d_clone_eq() {
    let j = Joint2D::default()
        .with_body_a(Entity::new(1, 1))
        .with_body_b(Entity::new(2, 1))
        .with_break_force(Some(100.0))
        .unwrap();
    assert_eq!(j.clone(), j);
}

#[test]
fn a_kind_out_of_range_is_refused_and_leaves_the_joint_as_it_was() {
    let mut joint = Joint2D::default();
    let start = joint.clone();
    for kind in [
        JointKind2D::Revolute {
            limits: Some((1.0, -1.0)),
            motor: None,
        },
        JointKind2D::Prismatic {
            axis: Vector2::ZERO,
            limits: None,
            motor: None,
        },
        JointKind2D::Distance { max_distance: 0.0 },
        JointKind2D::Spring {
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
