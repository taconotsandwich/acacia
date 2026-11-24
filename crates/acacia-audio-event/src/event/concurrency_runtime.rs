use super::{AudioEvents, EventInstance, EventState};
use acacia_audio_core::AudioError;
use acacia_audio_device::StealingMode;
use acacia_audio_device::{
    ConcurrencyPlayback, ConcurrencyReason, ConcurrencyScope,
    event::concurrency::{DecisionCause, Member, MemberSource, PlanError, Rejection, Victims},
};
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::voice::fade::Fade;
use std::sync::Arc;

impl AudioEvents {
    /// Owner zero represents unowned playback. Ownership can be set before
    /// starting or after stopping, and is inherited by referenced events.
    pub fn set_concurrency_owner(
        &mut self,
        id: AudioEventId,
        owner: u64,
    ) -> Result<(), AudioError> {
        let instance = self.instance_mut(id)?;
        if !matches!(instance.state, EventState::Created | EventState::Stopped) {
            return Err(invalid("cannot change concurrency owner while playing"));
        }
        instance.concurrency_owner = owner;
        Ok(())
    }

    pub(super) fn admit_event(&mut self, id: AudioEventId) -> Result<(), AudioError> {
        self.refresh_concurrency_members();
        self.admit_event_with_members(id)
    }

    pub(super) fn refresh_concurrency_members(&mut self) {
        let mut concurrency = self.concurrency.lock();
        let listeners = concurrency.listeners;
        concurrency.prune_finished();
        for (id, instance) in self.instances.iter_mut() {
            if let Some(fade) = concurrency
                .forced_stops
                .remove(&ConcurrencyPlayback::Event(*id))
            {
                mark_stopping(instance, fade);
            }
        }
        concurrency.members.retain(|id, _| {
            let ConcurrencyPlayback::Event(id) = id else {
                return true;
            };
            self.instances.get(id).is_none_or(|instance| {
                matches!(instance.state, EventState::Playing | EventState::Sustaining)
            })
        });
        for (id, instance) in self.instances.iter() {
            if let Some(current) = concurrency
                .members
                .get_mut(&ConcurrencyPlayback::Event(*id))
            {
                let order = current.order;
                *current = member(instance, &listeners);
                current.order = order;
            }
        }
    }

    fn admit_event_with_members(&mut self, id: AudioEventId) -> Result<(), AudioError> {
        let incoming = self
            .instances
            .get(&id)
            .ok_or_else(|| invalid("unknown event"))?;
        let mut concurrency = self.concurrency.lock();
        let playing = || {
            concurrency.members.iter().filter(|(_, candidate)| {
                candidate.event_name() == Some(incoming.definition.name.as_str())
            })
        };
        let mut victims = Victims::default();
        if playing().count() >= usize::from(incoming.definition.max_instances) {
            let victim = match incoming.definition.stealing {
                StealingMode::None => {
                    let rejection = Rejection {
                        cause: DecisionCause {
                            scope: ConcurrencyScope::Event,
                            name: incoming.definition.name.as_str(),
                            reason: ConcurrencyReason::EventLimit,
                            rule: None,
                        },
                        message: "event instance limit reached",
                    };
                    return Err(concurrency.reject(
                        ConcurrencyPlayback::Event(id),
                        incoming.concurrency_owner,
                        rejection,
                    ));
                }
                StealingMode::Oldest => playing().min_by_key(|(id, member)| (member.order, *id)),
                StealingMode::Quietest => playing()
                    .min_by(|a, b| a.1.volume.total_cmp(&b.1.volume).then_with(|| a.0.cmp(b.0))),
            }
            .expect("nonempty event candidates");
            concurrency.plan_stop(
                &mut victims,
                *victim.0,
                incoming.definition.fade_out,
                Some(DecisionCause {
                    scope: ConcurrencyScope::Event,
                    name: incoming.definition.name.as_str(),
                    reason: ConcurrencyReason::EventLimit,
                    rule: Some(if incoming.definition.stealing == StealingMode::Oldest {
                        acacia_audio_mixer::event::concurrency::ConcurrencyRule::StopOldest
                    } else {
                        acacia_audio_mixer::event::concurrency::ConcurrencyRule::StopQuietest
                    }),
                }),
            )?;
        }
        let incoming = member(incoming, &concurrency.listeners);
        let now = concurrency.clock.current_samples();
        let rate = concurrency.clock.sample_rate();
        let victims = match concurrency.plan(&incoming, now, rate, victims) {
            Ok(victims) => victims,
            Err(PlanError::Admission(error)) => return Err(error),
            Err(PlanError::Rejected(rejection)) => {
                return Err(concurrency.reject(
                    ConcurrencyPlayback::Event(id),
                    incoming.owner,
                    rejection,
                ));
            }
        };
        let undo = concurrency.admit(
            ConcurrencyPlayback::Event(id),
            incoming,
            &victims,
            now,
            rate,
        )?;
        concurrency.commit(undo, &victims);
        for (id, stop) in victims.iter() {
            let fade = stop.fade;
            if let ConcurrencyPlayback::Event(event) = id
                && let Some(victim) = self.instances.get_mut(event)
            {
                mark_stopping(victim, fade);
                continue;
            }
            concurrency
                .forced_stops
                .replace_or_insert_reserved(*id, fade);
        }
        Ok(())
    }

    pub(super) fn update_concurrency_member(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
    ) {
        let mut concurrency = self.concurrency.lock();
        let listeners = concurrency.listeners;
        if let Some(fade) = concurrency
            .forced_stops
            .remove(&ConcurrencyPlayback::Event(id))
        {
            mark_stopping(instance, fade);
        }
        if !matches!(instance.state, EventState::Playing | EventState::Sustaining) {
            concurrency.members.remove(&ConcurrencyPlayback::Event(id));
        } else if let Some(current) = concurrency.members.get_mut(&ConcurrencyPlayback::Event(id)) {
            let order = current.order;
            *current = member(instance, &listeners);
            current.order = order;
        }
    }
}

fn member(
    instance: &EventInstance,
    listeners: &acacia_audio_spatial::spatial::listeners::ListenerSet,
) -> Member {
    let position = instance.spatial_position();
    let selection = instance.effective_listeners();
    Member {
        ducking: [None; 8],
        source: MemberSource::Event(Arc::clone(&instance.definition)),
        priority: instance.definition.priority,
        protected: false,
        monitor: None,
        position,
        listeners: selection,
        owner: instance.concurrency_owner,
        order: 0,
        volume: (f64::from(instance.volume) * f64::from(instance.inherited.volume))
            .min(f64::from(f32::MAX)) as f32,
        distance: position.map_or(0.0, |position| {
            listeners.select(selection, position).distance()
        }),
    }
}

fn mark_stopping(instance: &mut EventInstance, fade: Fade) {
    instance.state = EventState::Stopping;
    instance.stop_fade = fade;
    instance.reset_parameters();
}

fn invalid(message: &str) -> AudioError {
    AudioError::InvalidEvent(message.into())
}

impl Drop for AudioEvents {
    fn drop(&mut self) {
        let mut concurrency = self.concurrency.lock();
        for id in self.instances.keys() {
            concurrency.members.remove(&ConcurrencyPlayback::Event(*id));
            concurrency
                .forced_stops
                .remove(&ConcurrencyPlayback::Event(*id));
        }
    }
}
