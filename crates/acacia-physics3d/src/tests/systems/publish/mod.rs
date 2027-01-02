use acacia_core::engine::EntityBits;
use acacia_core::{Entity, PhysicsEventPhase, Vector3};
use acacia_events::{EngineEventQueue, EventBlock, EventId};
use smallvec::SmallVec;

use super::push_collision_3d;

#[test]
fn a_collision_reaches_the_engine_event_with_its_impulses_and_relative_velocity() {
    let event = crate::engine::collision_event_3d(
        Entity::new(1, 1),
        Entity::new(2, 1),
        PhysicsEventPhase::Enter,
        SmallVec::new(),
        4.0,
        Vector3::new(0.5, 0.25, 0.125),
        Vector3::new(1.0, -6.0, 2.0),
    );
    let mut queue = EngineEventQueue::new();

    push_collision_3d(&mut queue, &event);

    let records: Vec<_> = queue
        .iter_from(EventBlock::PHYSICS3D_MASK, 0)
        .map(|entry| *entry.record)
        .collect();
    assert_eq!(records.len(), 1);
    let record = records[0];
    assert_eq!(record.event_id, EventId::PHYSICS3D_COLLISION.0);
    assert_eq!(
        [record.f32_0, record.f32_1, record.f32_2, record.f32_3],
        [4.0, 0.5, 0.25, 0.125],
        "the normal impulse, then the tangent impulse"
    );
    assert_eq!(
        [record.f32_4, record.f32_5, record.f32_6],
        [1.0, -6.0, 2.0],
        "the relative velocity follows the impulses"
    );
}
