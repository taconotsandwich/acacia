use std::sync::{Arc, atomic::Ordering};

use acacia_core::Entity;
use acacia_ecs::world::World;

use crate::{
    bindings::ResolvedCallback,
    completion::{CompletionQueueFfi, TweenCompleted, TweenCompletedFfiEntry},
    dispatch::{Sink, invoke},
    handle::PlaybackLease,
    id::{SlotId, TweenId},
    lifecycle::{TweenOutcome, TweenTerminated},
};

use super::{TweenRuntime, playback::NodeContent};

pub(super) enum Notification {
    Marker {
        playback: TweenId,
        callback: ResolvedCallback,
        suppressed: bool,
    },
    Termination {
        lease: Arc<PlaybackLease>,
        suppress_completion: bool,
    },
    Release {
        callback: ResolvedCallback,
    },
}

impl TweenRuntime {
    pub(super) fn retire_scheduled(
        &mut self,
        world: &mut World,
        id: SlotId,
        outcome: TweenOutcome,
        at: f64,
    ) {
        let Some(root_order) = self.playbacks.get(id).map(|playback| playback.sequence) else {
            return;
        };
        self.retire(world, id, outcome);
        for notification in self.endings.drain(..) {
            self.scheduled.push(super::ScheduledNotification {
                at,
                root_order,
                order: self.scheduled.len(),
                notification,
            });
        }
    }

    pub(super) fn retire(&mut self, world: &mut World, id: SlotId, outcome: TweenOutcome) {
        let Some(playback) = self.playbacks.remove(id) else {
            return;
        };
        self.live_nodes -= playback.nodes.len();
        self.live_writes -= playback.write_capacity();
        self.live_callback_nodes -= playback
            .nodes
            .iter()
            .filter(|node| matches!(node.content, NodeContent::Callback(_)))
            .count();
        playback.lease.terminate(outcome);
        let entity = playback
            .nodes
            .iter()
            .find_map(|node| match &node.content {
                NodeContent::Leaf { target, .. } => Some(target.entity()),
                _ => None,
            })
            .unwrap_or(Entity::PLACEHOLDER);
        if outcome == TweenOutcome::Completed {
            world.register_event::<TweenCompleted>();
            world.send_event(TweenCompleted {
                tween_id: playback.lease.identity(),
                entity,
                callback_id: 0,
            });
        }
        world.register_event::<TweenTerminated>();
        world.send_event(TweenTerminated {
            tween_id: playback.lease.identity(),
            entity,
            outcome,
        });
        self.endings.push(Notification::Termination {
            lease: playback.lease.clone(),
            suppress_completion: false,
        });
        for node in &playback.nodes {
            if let NodeContent::Callback(callback) = &node.content {
                self.endings.push(Notification::Release {
                    callback: callback.clone(),
                });
            }
        }
    }

    pub(super) fn flush_endings(&mut self) {
        self.callbacks.extend(self.endings.drain(..));
    }
}

impl Notification {
    pub(super) fn dispatch(self, world: &mut World, sink: &mut impl Sink) {
        match self {
            Self::Marker {
                suppressed: true, ..
            } => {}
            Self::Marker {
                playback,
                callback: ResolvedCallback::Native(callback),
                ..
            } => invoke(sink, playback, || callback(world)),
            #[cfg(feature = "ffi")]
            Self::Marker {
                callback: ResolvedCallback::Managed(id),
                ..
            } => managed(world, id, 2),
            Self::Release {
                callback: ResolvedCallback::Native(_),
                ..
            } => sink.released(1),
            #[cfg(feature = "ffi")]
            Self::Release {
                callback: ResolvedCallback::Managed(id),
                ..
            } => managed(world, id, 0),
            Self::Termination {
                lease,
                suppress_completion,
            } => {
                let (complete, terminated) = {
                    let mut observers = lease.observers.lock().unwrap_or_else(|p| p.into_inner());
                    observers.delivered = true;
                    for error in observers.failures.drain(..) {
                        sink.failed(lease.identity(), error);
                    }
                    (observers.complete.take(), observers.terminated.take())
                };
                sink.released(u32::from(complete.is_some()) + u32::from(terminated.is_some()));
                let result = lease.snapshot().result.expect("retired lease has a result");
                if !suppress_completion && result.outcome == TweenOutcome::Completed {
                    if let Some(callback) = complete {
                        invoke(sink, result.id, || callback(world));
                    }
                }
                if let Some(callback) = terminated {
                    invoke(sink, result.id, || callback(world, result));
                }
                let id = lease.managed_observer.swap(0, Ordering::AcqRel);
                if id != 0 {
                    managed(world, id, if suppress_completion { 3 } else { 4 });
                }
            }
        }
    }
}

fn managed(world: &mut World, callback_id: u64, invoke: u8) {
    if world.get_resource::<CompletionQueueFfi>().is_none() {
        world.insert_resource(CompletionQueueFfi::default());
    }
    if let Some(queue) = world.get_resource_mut::<CompletionQueueFfi>() {
        queue.pending.push_back(TweenCompletedFfiEntry {
            tween_id_index: u32::MAX,
            tween_id_generation: 0,
            entity_bits: 0,
            callback_id,
            invoke,
        });
    }
}
