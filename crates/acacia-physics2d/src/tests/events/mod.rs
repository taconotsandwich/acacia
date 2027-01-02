use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn joint_break_event_2d_constructs() {
    let e = JointBrokenEvent2D {
        joint_entity: Entity::new(3, 1),
        body_a: Entity::new(1, 1),
        body_b: Entity::new(2, 1),
        breaking_force: 200.0,
        breaking_torque: 50.0,
    };
    assert_eq!(e.breaking_force, 200.0);
    assert_eq!(e.breaking_torque, 50.0);
}
