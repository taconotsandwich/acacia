use acacia_core::engine::EntityBits;
use std::sync::{Arc, atomic::Ordering};

use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_events::{EngineEventQueue, EventDraft, EventId, EventPhase, ValueShape};

use crate::{
    bindings::ResolvedCallback,
    completion::TweenCompleted,
    dispatch::{Sink, invoke},
    handle::{LeaselessRetirement, PlaybackLease, RetirementCallbacks, TweenResult},
    id::{SlotId, TweenId},
    lifecycle::{TweenOutcome, TweenTerminated},
};

use super::{Tween, playback::NodeContent};

#[cfg(test)]
#[path = "../tests/runtime/events.rs"]
mod tests;

pub(super) enum Notification {
    OutputRelease {
        callback: crate::output::OutputCallback,
        reservation: crate::capacity::CallbackReservation,
    },
    Marker {
        playback: TweenId,
        callback: ResolvedCallback,
        suppressed: bool,
    },
    Termination {
        lease: Arc<PlaybackLease>,
        suppress_completion: bool,
    },
    /// A retired root that had callbacks but never needed a lease.
    Retirement {
        retirement: Box<LeaselessRetirement>,
        suppress_completion: bool,
    },
    Release {
        callback: ResolvedCallback,
        reservation: crate::capacity::CallbackReservation,
    },
}

impl Tween {
    pub(super) fn retire_scheduled(&mut self, world: &mut World, id: SlotId, outcome: TweenOutcome, at: f64) {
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
        let Some(mut playback) = self.playbacks.remove(id) else {
            return;
        };
        self.retirement_headroom = self.retirement_headroom.saturating_sub(1);
        self.domain_order.remove(id);
        self.schedule_epoch += 1;
        self.play_headroom = 0;
        self.unguarded_roots -= usize::from(!playback.guarded_by_structure);
        self.ownership.remove(&mut playback);
        self.live_nodes -= playback.nodes.len();
        self.live_sequences -= u32::from(matches!(playback.nodes[0].content, NodeContent::Sequence));
        self.live_writes -= playback.write_capacity();
        self.live_outputs -= playback.output_count();
        self.live_field_writers -= playback.field_writers;
        self.live_callback_nodes -= playback.output_count()
            + playback
                .nodes
                .iter()
                .filter(|node| matches!(node.content, NodeContent::Callback(_)))
                .count();
        playback.update_snapshot();
        // A retirement that won outside the world decides the reported outcome.
        let outcome = playback
            .lease
            .as_ref()
            .map_or(outcome, |lease| lease.terminate(outcome).outcome);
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
                tween_id: playback.id,
                entity,
                callback_id: 0,
            });
            let mut draft = EventDraft::new(EventId::TWEEN_COMPLETED, EventPhase::End);
            draft.value_shape = Some(ValueShape::List);
            draft.source_entity = entity;
            draft.target_id = u64::from(playback.id.slot.index);
            draft.subject_u64 = playback.id.session;
            draft.u64_aux = u64::from(playback.id.slot.generation);
            EngineEventQueue::ensure_mut(world).push(draft);
        }
        world.register_event::<TweenTerminated>();
        world.send_event(TweenTerminated {
            tween_id: playback.id,
            entity,
            outcome,
        });
        let term_phase = match outcome {
            TweenOutcome::Killed
            | TweenOutcome::Canceled
            | TweenOutcome::SessionReset
            | TweenOutcome::ConflictRejected => EventPhase::Cancel,
            _ => EventPhase::End,
        };
        let mut draft = EventDraft::new(EventId::TWEEN_TERMINATED, term_phase);
        draft.value_shape = Some(ValueShape::List);
        draft.source_entity = entity;
        draft.target_id = u64::from(playback.id.slot.index);
        draft.subject_u64 = playback.id.session;
        draft.u64_aux = u64::from(playback.id.slot.generation);
        draft.u32_0 = outcome as u32;
        EngineEventQueue::ensure_mut(world).push(draft);
        if let Some(lease) = &playback.lease {
            self.endings.push(Notification::Termination {
                lease: lease.clone(),
                suppress_completion: false,
            });
        }
        if let Some(mut retirement) = playback.retirement.take() {
            let snapshot = playback.snapshot();
            retirement.result = Some(TweenResult {
                id: playback.id,
                outcome,
                elapsed: snapshot.elapsed,
                completed_cycles: snapshot.completed_cycles,
            });
            self.endings.push(Notification::Retirement {
                retirement,
                suppress_completion: false,
            });
        }
        self.release_outputs(&mut playback);
        playback.release_output_slots(&mut self.outputs);
        for node in &playback.nodes {
            if let NodeContent::Callback(callback) = &node.content {
                self.endings.push(Notification::Release {
                    callback: callback.clone(),
                    reservation: playback
                        .marker_reservations
                        .as_mut()
                        .expect("admitted markers reserved")
                        .split_one(),
                });
            }
        }
        self.storage.recycle(&mut playback);
    }

    pub(super) fn release_outputs(&mut self, playback: &mut super::playback::Playback) {
        for node in &playback.nodes {
            if let NodeContent::Leaf { target, .. } = &node.content
                && let Some(output) = target.output()
            {
                self.endings.push(Notification::OutputRelease {
                    callback: output.callback.clone(),
                    reservation: playback
                        .marker_reservations
                        .as_mut()
                        .expect("admitted outputs reserved")
                        .split_one(),
                });
            }
        }
    }

    pub(super) fn flush_endings(&mut self) {
        self.callbacks.extend(self.endings.drain(..));
    }
}

impl Notification {
    /// Returns the box a leaseless retirement arrived in, emptied for reuse.
    pub(super) fn dispatch(self, world: &mut World, sink: &mut impl Sink) -> Option<Box<LeaselessRetirement>> {
        match self {
            Self::OutputRelease { callback, reservation } => {
                drop(reservation);
                match callback {
                    crate::output::OutputCallback::Native(_) => sink.released(1),
                    #[cfg(feature = "script-bridge")]
                    crate::output::OutputCallback::Managed(id) => managed(world, id, 0),
                }
            }
            Self::Marker { suppressed: true, .. } => {}
            Self::Marker {
                playback,
                callback: ResolvedCallback::Native(callback),
                ..
            } => invoke(sink, playback, || callback(world)),
            #[cfg(feature = "script-bridge")]
            Self::Marker {
                callback: ResolvedCallback::Managed(id),
                ..
            } => managed(world, id, 2),
            Self::Release {
                callback: ResolvedCallback::Native(_),
                reservation,
            } => {
                drop(reservation);
                sink.released(1);
            }
            #[cfg(feature = "script-bridge")]
            Self::Release {
                callback: ResolvedCallback::Managed(id),
                reservation,
            } => {
                drop(reservation);
                managed(world, id, 0);
            }
            Self::Termination {
                lease,
                suppress_completion,
            } => {
                let callbacks = {
                    let mut observers = lease.observers.lock().unwrap_or_else(|p| p.into_inner());
                    observers.delivered = true;
                    observers.managed_reservations = Default::default();
                    for error in observers.failures.drain(..) {
                        sink.failed(lease.identity(), error);
                    }
                    std::mem::take(&mut observers.callbacks)
                };
                let result = lease.snapshot().result.expect("retired lease has a result");
                deliver_retirement(world, sink, callbacks, result, suppress_completion);
                let id = lease.managed_observer.swap(0, Ordering::AcqRel);
                if id != 0 {
                    managed(world, id, if suppress_completion { 3 } else { 4 });
                }
            }
            Self::Retirement {
                mut retirement,
                suppress_completion,
            } => {
                let callbacks = std::mem::take(&mut retirement.callbacks);
                let result = retirement.result.take().expect("retirement records its result");
                deliver_retirement(world, sink, callbacks, result, suppress_completion);
                return Some(retirement);
            }
        }
        None
    }
}

fn deliver_retirement(
    world: &mut World,
    sink: &mut impl Sink,
    callbacks: RetirementCallbacks,
    result: TweenResult,
    suppress_completion: bool,
) {
    // Each reservation drops with its callback's slot, before any callback runs.
    let complete = callbacks.complete.map(|(callback, _)| callback);
    let terminated = callbacks.terminated.map(|(callback, _)| callback);
    sink.released(u32::from(complete.is_some()) + u32::from(terminated.is_some()));
    if !suppress_completion
        && result.outcome == TweenOutcome::Completed
        && let Some(callback) = complete
    {
        invoke(sink, result.id, || callback(world));
    }
    if let Some(callback) = terminated {
        invoke(sink, result.id, || callback(world, result));
    }
}

fn managed(world: &mut World, callback_id: u64, invoke: u8) {
    let (id, phase, shape) = match invoke {
        0 => (EventId::TWEEN_RELEASE, EventPhase::End, ValueShape::Id),
        2 => (EventId::TWEEN_CALLBACK, EventPhase::End, ValueShape::List),
        3 => (EventId::TWEEN_OBSERVER, EventPhase::Cancel, ValueShape::List),
        4 => (EventId::TWEEN_OBSERVER, EventPhase::End, ValueShape::List),
        _ => return,
    };
    let mut draft = EventDraft::new(id, phase);
    draft.value_shape = Some(shape);
    draft.subject_u64 = callback_id;
    draft.u32_0 = u32::from(invoke);
    EngineEventQueue::ensure_mut(world).push(draft);
}
