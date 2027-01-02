use crate::id::TweenId;
use acacia_core::Entity;
use acacia_ecs::{World, event::Event};
use acacia_events::{EngineEventQueue, EventBlock, EventId, EventPhase};

/// The reason a playback relinquished its target and callback ownership.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
#[non_exhaustive]
pub enum TweenOutcome {
    Completed,
    Killed,
    Canceled,
    Replaced,
    TargetDestroyed,
    BindingInvalidated,
    SessionReset,
    ConflictRejected,
}

#[derive(Clone, Copy, Debug)]
pub struct TweenTerminated {
    pub tween_id: TweenId,
    pub entity: Entity,
    pub outcome: TweenOutcome,
}

impl Event for TweenTerminated {}

pub(crate) fn reset(world: &mut World) {
    if let Some(mut queue) = world.get_resource_mut::<EngineEventQueue>() {
        queue.map_open_domain(EventBlock::TWEEN_MASK, |record| {
            if record.event_id == EventId::TWEEN_OUTPUT.0 && record.u64_aux == 0 {
                return;
            }
            match EventId(record.event_id) {
                EventId::TWEEN_OBSERVER => {
                    record.phase = EventPhase::Cancel as u8;
                    record.u32_0 = 3;
                }
                EventId::TWEEN_CALLBACK | EventId::TWEEN_OUTPUT | EventId::TWEEN_RELEASE => {
                    record.event_id = EventId::TWEEN_RELEASE.0;
                    record.phase = EventPhase::End as u8;
                    record.u32_0 = 0;
                }
                _ => {}
            }
        });
    }
}
