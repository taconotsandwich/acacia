use super::*;
use acacia_core::PhysicsEventPhase;
use acacia_core::engine::EntityBits;

#[test]
fn collision_event_with_contacts() {
    let e = crate::engine::collision_event_3d(
        Entity::new(1, 1),
        Entity::new(2, 1),
        PhysicsEventPhase::Enter,
        SmallVec::from_vec(vec![ContactPoint3D {
            position: Vector3::new(0.0, 1.0, 0.0),
            normal: Vector3::UNIT_Y,
            penetration: 0.01,
            normal_impulse: 5.0,
        }]),
        5.0,
        Vector3::ZERO,
        Vector3::ZERO,
    );
    assert_eq!(e.contacts().len(), 1);
}

#[test]
fn trigger_event_phases() {
    assert_ne!(PhysicsEventPhase::Enter, PhysicsEventPhase::Exit);
}

#[test]
fn joint_broken_event() {
    let e = JointBrokenEvent3D {
        joint_entity: Entity::new(3, 1),
        body_a: Entity::new(1, 1),
        body_b: Entity::new(2, 1),
        breaking_force: 100.0,
        breaking_torque: 50.0,
    };
    assert_eq!(e.breaking_force, 100.0);
}
