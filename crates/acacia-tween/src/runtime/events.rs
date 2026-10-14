use std::sync::{Arc, atomic::Ordering};

use acacia_core::Entity;
use acacia_ecs::world::World;

use crate::{
    bindings::ResolvedCallback,
    completion::{CompletionQueueFfi, TweenCompleted, TweenCompletedFfiEntry},
    handle::PlaybackLease,
    id::SlotId,
    lifecycle::{TweenOutcome, TweenTerminated},
};

use super::{TweenRuntime, playback::NodeContent};

pub(super) enum Notification {
    Marker(ResolvedCallback),
    Termination {
        lease: Arc<PlaybackLease>,
        suppress_completion: bool,
    },
    #[cfg(feature = "ffi")]
    Release(u64),
}

pub type CallbackFailure = Box<dyn core::any::Any + Send>;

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
        #[cfg(feature = "ffi")]
        for node in &playback.nodes {
            if let NodeContent::Callback(ResolvedCallback::Managed(id)) = node.content {
                self.endings.push(Notification::Release(id));
            }
        }
    }

    pub(super) fn flush_endings(&mut self) {
        self.callbacks.extend(self.endings.drain(..));
    }
}

impl Notification {
    pub(super) fn dispatch(self, world: &mut World, failures: &mut Vec<CallbackFailure>) {
        match self {
            Self::Marker(ResolvedCallback::Native(callback)) => catch(failures, || callback(world)),
            #[cfg(feature = "ffi")]
            Self::Marker(ResolvedCallback::Managed(id)) => managed(world, id, 2),
            #[cfg(feature = "ffi")]
            Self::Release(id) => managed(world, id, 0),
            Self::Termination {
                lease,
                suppress_completion,
            } => {
                let (complete, terminated) = {
                    let mut observers = lease.observers.lock().unwrap_or_else(|p| p.into_inner());
                    observers.delivered = true;
                    failures.append(&mut observers.failures);
                    (observers.complete.take(), observers.terminated.take())
                };
                let result = lease.snapshot().result.expect("retired lease has a result");
                if !suppress_completion && result.outcome == TweenOutcome::Completed {
                    if let Some(callback) = complete {
                        catch(failures, || callback(world));
                    }
                }
                if let Some(callback) = terminated {
                    catch(failures, || callback(world, result));
                }
                let id = lease.managed_observer.swap(0, Ordering::AcqRel);
                if id != 0 {
                    managed(world, id, if suppress_completion { 3 } else { 4 });
                }
            }
        }
    }
}

fn catch(failures: &mut Vec<CallbackFailure>, callback: impl FnOnce()) {
    if let Err(error) = std::panic::catch_unwind(core::panic::AssertUnwindSafe(callback)) {
        failures.push(error);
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
