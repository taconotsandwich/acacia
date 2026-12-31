//! The callbacks scripts registered for the notices of audio events, and the
//! system that calls them: the Rust twin of the C# audio event dispatcher.
//!
//! The audio update queues a notice only when a registration can receive it.
//! [`audio_script_callbacks`] calls the queued notices in the next frame's
//! `EarlyUpdate`, on the game thread, in the order the update raised them
//! and, for one notice, in registration order.

use std::sync::Arc;

use acacia_audio_core::{AudioError, AudioEventId};
use acacia_audio_device::notices::{AudioEventStoppedNotice, AudioMarkerNotice, PendingNotice};
use acacia_audio_event_model::AudioEvent;
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_script_host::bound::BoundCallback;
use acacia_script_host::ctx::ScriptCtx;

use super::script_audio::{AudioEventStopped, AudioMarker, missing_events};
use super::script_instance::AudioEventInstance;
use super::{AudioEvents, EventInstance};

/// One callback a script registered for audio notices, as
/// [`AudioEventInstance::on_marker`], [`AudioEventInstance::on_stopped`] and
/// `Audio::register_programmer_callback` return it: what C# returns as an
/// `IDisposable`.
///
/// The handle is plain data. Dropping it does nothing: the callback stays
/// registered until [`release`](Self::release), until its event instance is
/// released, or until the script instance that registered it is destroyed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct AudioSubscription {
    id: u64,
    scope: u32,
}

impl AudioSubscription {
    /// End the registration, as C# `Dispose` does: the callback is not called
    /// again. Releasing one that ended already does nothing.
    pub fn release(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
        if self.scope == events.script_scope {
            events.script_callbacks.remove(self.id);
        }
        Ok(())
    }
}

/// A callback of the notices of one event instance.
struct Registration<A> {
    subscription: u64,
    event: AudioEventId,
    callback: BoundCallback<A>,
}

/// A callback of the programmer requests of every instance of one asset.
struct ProgrammerRegistration {
    subscription: u64,
    asset: Handle<AudioEvent>,
    callback: BoundCallback<AudioEventInstance>,
}

/// A notice at least one registration waited for when the update raised it.
enum Notice {
    Marker(AudioEventId, AudioMarker),
    Stopped(AudioEventId),
    Programmer(AudioEventId),
}

/// The registrations of one `AudioEvents`, each list in registration order,
/// and the notices the last audio update raised for them.
#[derive(Default)]
pub(crate) struct ScriptCallbacks {
    last_subscription: u64,
    markers: Vec<Registration<AudioMarker>>,
    stops: Vec<Registration<AudioEventStopped>>,
    programmers: Vec<ProgrammerRegistration>,
    notices: Vec<Notice>,
}

impl ScriptCallbacks {
    fn is_idle(&self) -> bool {
        self.notices.is_empty() && self.markers.is_empty() && self.stops.is_empty() && self.programmers.is_empty()
    }

    fn next_subscription(&mut self) -> u64 {
        self.last_subscription += 1;
        self.last_subscription
    }

    fn remove(&mut self, subscription: u64) {
        self.markers.retain(|entry| entry.subscription != subscription);
        self.stops.retain(|entry| entry.subscription != subscription);
        self.programmers.retain(|entry| entry.subscription != subscription);
    }

    /// Drops the callbacks of `event`: a script that released the instance
    /// hears no more of it.
    pub(super) fn forget_event(&mut self, event: AudioEventId) {
        self.markers.retain(|entry| entry.event != event);
        self.stops.retain(|entry| entry.event != event);
    }
}

/// Binds `call` to the script instance `ctx` runs.
pub(super) fn bind<S, A, F>(
    ctx: &ScriptCtx<'_>,
    operation: &'static str,
    call: F,
) -> Result<BoundCallback<A>, AudioError>
where
    S: 'static,
    A: 'static,
    F: Fn(&mut S, &mut ScriptCtx<'_>, &mut A) + Send + Sync + 'static,
{
    BoundCallback::bind(ctx, operation, call)
        .ok_or_else(|| AudioError::InvalidEvent("an audio callback is registered by a running script instance".into()))
}

impl AudioEvents {
    fn subscription(&self, id: u64) -> AudioSubscription {
        AudioSubscription {
            id,
            scope: self.script_scope,
        }
    }

    pub(super) fn subscribe_marker(
        &mut self,
        event: AudioEventId,
        callback: BoundCallback<AudioMarker>,
    ) -> AudioSubscription {
        let subscription = self.script_callbacks.next_subscription();
        self.script_callbacks.markers.push(Registration {
            subscription,
            event,
            callback,
        });
        self.subscription(subscription)
    }

    pub(super) fn subscribe_stopped(
        &mut self,
        event: AudioEventId,
        callback: BoundCallback<AudioEventStopped>,
    ) -> AudioSubscription {
        let subscription = self.script_callbacks.next_subscription();
        self.script_callbacks.stops.push(Registration {
            subscription,
            event,
            callback,
        });
        self.subscription(subscription)
    }

    pub(super) fn subscribe_programmer(
        &mut self,
        asset: Handle<AudioEvent>,
        callback: BoundCallback<AudioEventInstance>,
    ) -> AudioSubscription {
        let subscription = self.script_callbacks.next_subscription();
        self.script_callbacks.programmers.push(ProgrammerRegistration {
            subscription,
            asset,
            callback,
        });
        self.subscription(subscription)
    }

    /// How many callbacks scripts hold registered.
    #[cfg(test)]
    pub(crate) fn script_callback_count(&self) -> usize {
        let callbacks = &self.script_callbacks;
        callbacks.markers.len() + callbacks.stops.len() + callbacks.programmers.len()
    }

    /// Keeps `notice` for [`audio_script_callbacks`] when a registration can
    /// receive it. A marker is resolved here, while the definition of an
    /// instance the update released is still kept.
    pub(crate) fn queue_script_notice(&mut self, notice: &PendingNotice) {
        let queued = match notice {
            PendingNotice::Marker(AudioMarkerNotice { event, index, .. }) => {
                if !self.script_callbacks.markers.iter().any(|entry| entry.event == *event) {
                    return;
                }
                let Some(marker) = self.marker(*event, *index) else {
                    return;
                };
                Notice::Marker(
                    *event,
                    AudioMarker {
                        name: marker.name.clone(),
                        position: f64::from(marker.position_seconds),
                    },
                )
            }
            PendingNotice::EventStopped(AudioEventStoppedNotice { event }) => {
                if !self.script_callbacks.stops.iter().any(|entry| entry.event == *event) {
                    return;
                }
                Notice::Stopped(*event)
            }
            PendingNotice::ProgrammerRequest(request) => {
                if self.script_callbacks.programmers.is_empty() {
                    return;
                }
                Notice::Programmer(request.event)
            }
            _ => return,
        };
        self.script_callbacks.notices.push(queued);
    }
}

/// The registration of `event` after subscription `after` that existed when
/// the notice began, `limit` being the last one that did.
fn next_of_event<A: 'static>(
    world: &World,
    registrations: fn(&ScriptCallbacks) -> &[Registration<A>],
    event: AudioEventId,
    after: u64,
    limit: u64,
) -> Option<(u64, BoundCallback<A>)> {
    let events = world.get_resource::<AudioEvents>()?;
    registrations(&events.script_callbacks)
        .iter()
        .find(|entry| entry.subscription > after && entry.subscription <= limit && entry.event == event)
        .map(|entry| (entry.subscription, entry.callback.clone()))
}

/// Calls the callbacks of `event` with `argument`: those registered before
/// the notice and not released since, a callback's own releases included.
/// No borrow of `AudioEvents` is held while a callback runs.
fn deliver<A: 'static>(
    world: &mut World,
    registrations: fn(&ScriptCallbacks) -> &[Registration<A>],
    event: AudioEventId,
    argument: &mut A,
) {
    let limit = last_subscription(world);
    let mut after = 0;
    while let Some((subscription, callback)) = next_of_event(world, registrations, event, after, limit) {
        after = subscription;
        callback.invoke(world, argument);
    }
}

fn last_subscription(world: &World) -> u64 {
    world
        .get_resource::<AudioEvents>()
        .map_or(0, |events| events.script_callbacks.last_subscription)
}

/// The programmer registration after `after` whose asset `event` plays, and
/// the handle of `event`. None once a script released the instance.
fn next_programmer(
    world: &World,
    event: AudioEventId,
    after: u64,
    limit: u64,
) -> Option<(u64, BoundCallback<AudioEventInstance>, AudioEventInstance)> {
    let events = world.get_resource::<AudioEvents>()?;
    let instance = events.instance(event).filter(|instance| !instance.is_released())?;
    events
        .script_callbacks
        .programmers
        .iter()
        .find(|entry| {
            entry.subscription > after
                && entry.subscription <= limit
                && acacia_audio_event_model::engine::loaded_event(&entry.asset)
                    .is_some_and(|definition| std::ptr::eq(instance.definition(), Arc::as_ptr(&definition)))
        })
        .map(|entry| {
            (
                entry.subscription,
                entry.callback.clone(),
                AudioEventInstance::of(&events, event),
            )
        })
}

fn deliver_programmer(world: &mut World, event: AudioEventId) {
    let limit = last_subscription(world);
    let mut after = 0;
    while let Some((subscription, callback, mut instance)) = next_programmer(world, event, after, limit) {
        after = subscription;
        callback.invoke(world, &mut instance);
    }
}

/// Drops the registrations nothing can call any more: those of an instance
/// that is gone or released, and those whose script instance is gone.
fn drop_ended(world: &mut World) {
    world.resource_scope::<AudioEvents, _>(|world, mut events| {
        let ended = {
            let events = &*events;
            let callbacks = &events.script_callbacks;
            let gone = |event: AudioEventId| events.instance(event).is_none_or(EventInstance::is_released);
            callbacks
                .markers
                .iter()
                .any(|entry| gone(entry.event) || !entry.callback.is_attached(world))
                || callbacks
                    .stops
                    .iter()
                    .any(|entry| gone(entry.event) || !entry.callback.is_attached(world))
                || callbacks
                    .programmers
                    .iter()
                    .any(|entry| !entry.callback.is_attached(world))
        };
        if !ended {
            return;
        }
        let AudioEvents {
            instances,
            script_callbacks,
            ..
        } = &mut *events;
        let live = |event: AudioEventId| instances.get(&event).is_some_and(|instance| !instance.is_released());
        script_callbacks
            .markers
            .retain(|entry| live(entry.event) && entry.callback.is_attached(world));
        script_callbacks
            .stops
            .retain(|entry| live(entry.event) && entry.callback.is_attached(world));
        script_callbacks
            .programmers
            .retain(|entry| entry.callback.is_attached(world));
    });
}

/// Calls the script callbacks of the notices the last audio update raised,
/// then drops the registrations that ended. An instance the engine released
/// with its stop keeps its callbacks until that stop is delivered here.
pub(crate) fn audio_script_callbacks(world: &mut World) {
    if world
        .get_resource::<AudioEvents>()
        .is_none_or(|events| events.script_callbacks.is_idle())
    {
        return;
    }
    let mut notices = std::mem::take(&mut world.resource_mut::<AudioEvents>().script_callbacks.notices);
    for notice in notices.drain(..) {
        match notice {
            Notice::Marker(event, mut marker) => {
                deliver(world, |callbacks| callbacks.markers.as_slice(), event, &mut marker);
            }
            Notice::Stopped(event) => {
                let handle = world
                    .get_resource::<AudioEvents>()
                    .map(|events| AudioEventInstance::of(&events, event));
                if let Some(event_handle) = handle {
                    let mut stopped = AudioEventStopped { event: event_handle };
                    deliver(world, |callbacks| callbacks.stops.as_slice(), event, &mut stopped);
                }
            }
            Notice::Programmer(event) => deliver_programmer(world, event),
        }
    }
    world.resource_mut::<AudioEvents>().script_callbacks.notices = notices;
    drop_ended(world);
}
