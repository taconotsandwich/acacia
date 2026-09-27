use super::concurrency::Member;
use super::{
    AudioEventId, AudioEvents, ConcurrencySettings, EventInstance, EventState, StealingMode,
};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::Placement;
use crate::{AudioError, Fade};
use std::{collections::BTreeMap, sync::Arc};

impl AudioEvents {
    pub(crate) fn bind_clock(&mut self, clock: Arc<crate::DspClock>) {
        if self
            .clock
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &clock))
        {
            return;
        }
        self.concurrency.rebase_clock(
            self.clock
                .as_ref()
                .map_or(0, |clock| clock.current_samples()),
            self.clock
                .as_ref()
                .map_or(48_000, |clock| clock.sample_rate()),
            clock.current_samples(),
            clock.sample_rate(),
        );
        self.clock = Some(clock);
    }

    pub fn configure_concurrency(
        &mut self,
        name: &str,
        settings: ConcurrencySettings,
    ) -> Result<(), AudioError> {
        self.concurrency.configure(name, settings)
    }

    pub fn concurrency_settings(&self, name: &str) -> Option<ConcurrencySettings> {
        self.concurrency.settings(name)
    }

    pub fn remove_concurrency(&mut self, name: &str) -> Result<(), AudioError> {
        self.concurrency.remove(name)
    }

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
        self.concurrency.members.retain(|id, _| {
            self.instances.get(id).is_none_or(|instance| {
                matches!(instance.state, EventState::Playing | EventState::Sustaining)
            })
        });
        for (id, instance) in &self.instances {
            if let Some(current) = self.concurrency.members.get_mut(id) {
                let order = current.order;
                *current = member(instance, self.listener_position);
                current.order = order;
            }
        }
    }

    fn admit_event_with_members(&mut self, id: AudioEventId) -> Result<(), AudioError> {
        let incoming = self
            .instances
            .get(&id)
            .ok_or_else(|| invalid("unknown event"))?;
        let mut playing: Vec<_> = self
            .concurrency
            .members
            .iter()
            .filter(|(_, candidate)| candidate.definition.name == incoming.definition.name)
            .map(|(id, candidate)| (*id, candidate.order, candidate.volume))
            .collect();
        let mut victims = BTreeMap::new();
        if playing.len() >= usize::from(incoming.definition.max_instances) {
            match incoming.definition.stealing {
                StealingMode::None => return Err(invalid("event instance limit reached")),
                StealingMode::Oldest => playing.sort_by_key(|(id, sample, _)| (*sample, *id)),
                StealingMode::Quietest => {
                    playing.sort_by(|a, b| a.2.total_cmp(&b.2).then_with(|| a.0.cmp(&b.0)))
                }
            }
            victims.insert(playing[0].0, incoming.definition.fade_out);
        }
        let incoming = member(incoming, self.listener_position);
        let now = self
            .clock
            .as_ref()
            .map_or(0, |clock| clock.current_samples());
        let rate = self
            .clock
            .as_ref()
            .map_or(48_000, |clock| clock.sample_rate());
        let victims = self.concurrency.plan(&incoming, now, rate, victims)?;
        self.concurrency.admit(id, incoming, &victims, now, rate);
        for (id, fade) in victims {
            if let Some(victim) = self.instances.get_mut(&id) {
                mark_stopping(victim, fade);
            } else {
                // A command instrument can start an independent event during
                // its own update. Its reservation still participates in limits.
                self.forced_stops.insert(id, fade);
            }
        }
        Ok(())
    }

    pub(super) fn update_concurrency_member(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
    ) {
        if let Some(fade) = self.forced_stops.remove(&id) {
            mark_stopping(instance, fade);
        }
        if !matches!(instance.state, EventState::Playing | EventState::Sustaining) {
            self.concurrency.members.remove(&id);
        } else if let Some(current) = self.concurrency.members.get_mut(&id) {
            let order = current.order;
            *current = member(instance, self.listener_position);
            current.order = order;
        }
    }
}

fn member(instance: &EventInstance, listener: glam::Vec3) -> Member {
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    let position: Option<glam::Vec3> = None;
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    let position: Option<glam::Vec3> = instance
        .inherited
        .placement
        .or(instance.placement)
        .and_then(|placement| match placement {
            #[cfg(feature = "dimension-3d")]
            Placement::At3D(position) => Some(position),
            #[cfg(feature = "dimension-2d")]
            Placement::At2D(position) => Some(position.extend(0.0)),
            #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
            _ => instance.position,
        });
    Member {
        definition: Arc::clone(&instance.definition),
        owner: instance.concurrency_owner,
        order: 0,
        volume: (f64::from(instance.volume) * f64::from(instance.inherited.volume))
            .min(f64::from(f32::MAX)) as f32,
        distance: position.map_or(0.0, |position| position.distance(listener)),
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
