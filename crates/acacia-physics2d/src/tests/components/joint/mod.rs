use super::*;
use acacia_core::Entity;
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
fn joint_type_2d_default_is_fixed() {
    assert_eq!(JointType2D::default(), JointType2D::Fixed);
}

#[test]
fn joint_type_2d_serde_round_trip_distance() {
    let jt = JointType2D::Distance { max_distance: 5.0 };
    let s = serde_json::to_string(&jt).unwrap();
    let back: JointType2D = serde_json::from_str(&s).unwrap();
    assert_eq!(back, jt);
}

#[test]
fn joint_type_2d_serde_round_trip_revolute_with_motor() {
    let jt = JointType2D::Revolute {
        limits: Some((-1.0, 1.0)),
        motor: Some(acacia_physics_core::JointMotor {
            target_velocity: 2.0,
            target_position: 0.5,
            stiffness: 10.0,
            damping: 1.0,
            max_force: 50.0,
        }),
    };
    let s = serde_json::to_string(&jt).unwrap();
    let back: JointType2D = serde_json::from_str(&s).unwrap();
    assert_eq!(back, jt);
}

#[test]
fn joint_type_2d_serde_round_trip_prismatic() {
    let jt = JointType2D::Prismatic {
        axis: Vec2::new(1.0, 0.0),
        limits: Some((0.0, 3.0)),
        motor: None,
    };
    let s = serde_json::to_string(&jt).unwrap();
    let back: JointType2D = serde_json::from_str(&s).unwrap();
    assert_eq!(back, jt);
}

#[test]
fn joint_type_2d_serde_round_trip_spring() {
    let jt = JointType2D::Spring {
        rest_length: 2.0,
        stiffness: 100.0,
        damping: 5.0,
    };
    let s = serde_json::to_string(&jt).unwrap();
    let back: JointType2D = serde_json::from_str(&s).unwrap();
    assert_eq!(back, jt);
}

#[test]
fn joint_2d_component_name() {
    assert_eq!(Joint2D::name(), "Joint2D");
}

#[test]
fn joint_2d_clone_eq() {
    let j = Joint2D {
        body_a: Entity::new(1, 1),
        body_b: Entity::new(2, 1),
        joint_type: JointType2D::Fixed,
        anchor_a: Vec2::ZERO,
        anchor_b: Vec2::ZERO,
        break_force: Some(100.0),
        break_torque: None,
        enable_collision: false,
        broken: false,
    };
    assert_eq!(j.clone(), j);
}
