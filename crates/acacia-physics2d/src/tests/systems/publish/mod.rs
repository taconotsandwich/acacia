use acacia_core::engine::EntityBits;
use acacia_core::{Entity, PhysicsEventPhase, Vector2};
use acacia_events::{EngineEventQueue, EventBlock, EventId};
use smallvec::SmallVec;

use super::push_collision_2d;

#[test]
fn a_collision_reaches_the_engine_event_with_its_impulses_and_relative_velocity() {
    let event = crate::engine::collision_event_2d(
        Entity::new(1, 1),
        Entity::new(2, 1),
        PhysicsEventPhase::Enter,
        SmallVec::new(),
        4.0,
        0.5,
        Vector2::new(1.0, -6.0),
    );
    let mut queue = EngineEventQueue::new();

    push_collision_2d(&mut queue, &event);

    let records: Vec<_> = queue
        .iter_from(EventBlock::PHYSICS2D_MASK, 0)
        .map(|entry| *entry.record)
        .collect();
    assert_eq!(records.len(), 1);
    let record = records[0];
    assert_eq!(record.event_id, EventId::PHYSICS2D_COLLISION.0);
    assert_eq!(
        [record.f32_0, record.f32_1],
        [4.0, 0.5],
        "the normal impulse, then the tangent impulse"
    );
    assert_eq!(
        [record.f32_2, record.f32_3],
        [1.0, -6.0],
        "the relative velocity follows the impulses"
    );
}
