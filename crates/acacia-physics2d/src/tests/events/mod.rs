use super::*;

#[test]
fn collision_event_kind_serializes_snake_case() {
    let s = serde_json::to_string(&CollisionEventKind2D::Enter).unwrap();
    assert_eq!(s, "\"enter\"");
    let s = serde_json::to_string(&CollisionEventKind2D::Stay).unwrap();
    assert_eq!(s, "\"stay\"");
    let s = serde_json::to_string(&CollisionEventKind2D::Exit).unwrap();
    assert_eq!(s, "\"exit\"");
}

#[test]
fn trigger_event_kind_serializes_snake_case() {
    let s = serde_json::to_string(&TriggerEventKind2D::Enter).unwrap();
    assert_eq!(s, "\"enter\"");
}

#[test]
fn joint_break_event_2d_constructs() {
    let e = JointBreakEvent2D {
        joint_entity: Entity::new(3, 1),
        body_a: Entity::new(1, 1),
        body_b: Entity::new(2, 1),
        breaking_force: 200.0,
        breaking_torque: 50.0,
    };
    assert_eq!(e.breaking_force, 200.0);
    assert_eq!(e.breaking_torque, 50.0);
}
