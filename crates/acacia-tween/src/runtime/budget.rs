use acacia_ecs::world::World;
use acacia_events::{EngineEventQueue, EventBlock, EventId, FfiEngineEvent};

use super::TweenRuntime;

pub(crate) fn is_tween_bridge_notification(record: &FfiEngineEvent) -> bool {
    matches!(
        EventId(record.event_id),
        EventId::TWEEN_CALLBACK | EventId::TWEEN_OUTPUT | EventId::TWEEN_RELEASE | EventId::TWEEN_OBSERVER
    )
}

/// Notifications held in the queues other resources own.
#[derive(Clone, Copy)]
pub(super) struct ExternalPending {
    pub(super) queued: usize,
}

impl ExternalPending {
    pub(super) fn of(world: &World) -> Self {
        Self {
            queued: world.get_resource::<EngineEventQueue>().map_or(0, |q| {
                q.unread_count_matching(EventBlock::TWEEN_MASK, is_tween_bridge_notification)
            }),
        }
    }

    pub(super) fn of_exclusive(world: &mut World) -> Self {
        Self {
            queued: world.get_resource_mut::<EngineEventQueue>().map_or(0, |q| {
                q.unread_count_matching(EventBlock::TWEEN_MASK, is_tween_bridge_notification)
            }),
        }
    }
}

/// Queue space a play still has to claim, once the runtime's counted headroom
/// can no longer cover every live root retiring.
pub(super) struct QueueReservation {
    events: usize,
    completions: usize,
}

impl QueueReservation {
    pub(super) fn reserve(self, world: &mut World) {
        world
            .events()
            .send_queue::<crate::TweenCompleted>()
            .reserve(self.events);
        world
            .events()
            .send_queue::<crate::TweenTerminated>()
            .reserve(self.events);
        EngineEventQueue::ensure_mut(world)
            .reserve_records(self.events.saturating_mul(2).saturating_add(self.completions));
    }
}

impl TweenRuntime {
    /// Creation owns buffer growth. Provision an ordinary full retirement,
    /// including marker delivery and managed delegate-release records. Called
    /// once the new root is in the arena.
    pub(super) fn provision(&mut self) -> Option<QueueReservation> {
        let roots = self.playbacks.len();
        self.writes.reserve(self.live_writes);
        self.retiring.reserve(self.live_nodes + roots);
        if self.retirement_headroom >= roots {
            return None;
        }
        self.retirement_headroom = self.capacity();
        Some(QueueReservation {
            events: self.capacity(),
            completions: self.limits.pending_notifications as usize,
        })
    }
}
