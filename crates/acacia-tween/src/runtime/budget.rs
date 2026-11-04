use acacia_ecs::world::World;

use super::TweenRuntime;

/// Notifications held in the queues other resources own.
#[derive(Clone, Copy)]
pub(super) struct ExternalPending {
    pub(super) queued: usize,
    pub(super) preview_writers: usize,
}

impl ExternalPending {
    pub(super) fn of(world: &World) -> Self {
        let outputs = world.get_resource::<crate::output::OutputQueue>();
        Self {
            queued: outputs.as_ref().map_or(0, |q| q.pending_count())
                + world
                    .get_resource::<crate::CompletionQueueFfi>()
                    .map_or(0, |q| q.pending.len()),
            preview_writers: outputs.map_or(0, |q| q.preview_writers),
        }
    }

    pub(super) fn of_exclusive(world: &mut World) -> Self {
        let (outputs, preview_writers) = world
            .get_resource_mut::<crate::output::OutputQueue>()
            .map_or((0, 0), |q| (q.pending_count(), q.preview_writers));
        Self {
            queued: outputs
                + world
                    .get_resource_mut::<crate::CompletionQueueFfi>()
                    .map_or(0, |q| q.pending.len()),
            preview_writers,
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
        if let Some(queue) = world.get_resource_mut::<crate::CompletionQueueFfi>() {
            queue
                .pending
                .reserve(self.completions.saturating_sub(queue.pending.len()));
        }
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
