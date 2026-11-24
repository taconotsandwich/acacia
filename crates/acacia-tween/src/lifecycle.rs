use crate::{completion::CompletionQueueFfi, id::TweenId};
use acacia_core::Entity;
use acacia_ecs::{World, event::Event};

/// The reason a playback relinquished its target and callback ownership.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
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
    if let Some(queue) = world.get_resource_mut::<CompletionQueueFfi>() {
        for record in &mut queue.pending {
            if record.invoke == 5 && record.entity_bits == 0 {
                continue;
            }
            record.invoke = if matches!(record.invoke, 3 | 4) { 3 } else { 0 };
        }
    }
}
