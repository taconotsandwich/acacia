use super::instance::{AudioEventId, EventInstance, EventState};
use super::notices::{AudioNotice, Notices};
use super::parameter_value::{ParameterValue, invalid};
use super::selection::{Random, SelectionState};
use super::{AudioEventDefinition, Instrument, ParameterDefinition, ParameterFlags, StealingMode};
use crate::clock::BeatTracker;
use crate::{AudioClip, AudioError, Fade, Placement, Quantization};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

pub(super) struct GlobalParameter {
    pub definition: ParameterDefinition,
    pub value: ParameterValue,
}

pub struct AudioEvents {
    pub(super) instances: BTreeMap<AudioEventId, EventInstance>,
    pub(super) retired_definitions: BTreeMap<AudioEventId, Arc<AudioEventDefinition>>,
    pub(super) globals: HashMap<String, GlobalParameter>,
    pub(super) selections: HashMap<String, SelectionState>,
    pub(super) random: Random,
    pub(super) notices: Notices,
    pub(super) beat_tracker: BeatTracker,
    pub(super) last_sample: Option<u64>,
    pub(super) next_id: u32,
    pub(super) updating: usize,
    capacity: usize,
}

impl acacia_ecs::Resource for AudioEvents {}

impl Default for AudioEvents {
    fn default() -> Self {
        Self::new(512, 0x6163_6163_6961)
    }
}

impl AudioEvents {
    pub fn new(capacity: usize, seed: u64) -> Self {
        Self {
            instances: BTreeMap::new(),
            retired_definitions: BTreeMap::new(),
            globals: HashMap::new(),
            selections: HashMap::new(),
            random: Random::new(seed),
            notices: Notices::default(),
            beat_tracker: BeatTracker::new(),
            last_sample: None,
            next_id: 1,
            updating: 0,
            capacity,
        }
    }

    pub fn create(
        &mut self,
        definition: Arc<AudioEventDefinition>,
    ) -> Result<AudioEventId, AudioError> {
        definition.validate()?;
        if self.instances.len() + self.updating >= self.capacity {
            return Err(invalid("event capacity exhausted"));
        }
        for parameter in &definition.parameters {
            if parameter.flags.contains(ParameterFlags::GLOBAL)
                && let Some(global) = self.globals.get(&parameter.name)
                && global.definition != *parameter
            {
                return Err(invalid("conflicting global parameter definitions"));
            }
        }
        let id = AudioEventId(self.next_id);
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or_else(|| invalid("event IDs exhausted"))?;
        for parameter in &definition.parameters {
            if parameter.flags.contains(ParameterFlags::GLOBAL) {
                self.globals
                    .entry(parameter.name.clone())
                    .or_insert_with(|| GlobalParameter {
                        definition: parameter.clone(),
                        value: ParameterValue::new(parameter),
                    });
            }
        }
        self.instances.insert(id, EventInstance::new(definition));
        Ok(id)
    }

    pub fn instance(&self, id: AudioEventId) -> Option<&EventInstance> {
        self.instances.get(&id)
    }
    pub fn state(&self, id: AudioEventId) -> EventState {
        self.instance(id)
            .map_or(EventState::Stopped, EventInstance::state)
    }
    pub(super) fn instance_mut(
        &mut self,
        id: AudioEventId,
    ) -> Result<&mut EventInstance, AudioError> {
        self.instances
            .get_mut(&id)
            .filter(|instance| !instance.released)
            .ok_or_else(|| invalid("unknown or released event"))
    }

    pub fn start(
        &mut self,
        id: AudioEventId,
        quantization: Quantization,
    ) -> Result<(), AudioError> {
        let instance = self.instance_mut(id)?;
        if instance.is_runtime_owned() {
            return Err(invalid("a runtime-owned event cannot be restarted"));
        }
        if !matches!(instance.state, EventState::Created | EventState::Stopped) {
            return Err(invalid("event already started"));
        }
        let definition = Arc::clone(&instance.definition);
        let mut playing: Vec<_> = self
            .instances
            .iter()
            .filter(|(_, instance)| {
                instance.definition.name == definition.name
                    && matches!(instance.state, EventState::Playing | EventState::Sustaining)
            })
            .map(|(id, instance)| {
                (
                    *id,
                    instance.start_sample.unwrap_or(u64::MAX),
                    instance.volume,
                )
            })
            .collect();
        if playing.len() >= usize::from(definition.max_instances) {
            match definition.stealing {
                StealingMode::None => return Err(invalid("event instance limit reached")),
                StealingMode::Oldest => playing.sort_by_key(|(id, sample, _)| (*sample, *id)),
                StealingMode::Quietest => {
                    playing.sort_by(|a, b| a.2.total_cmp(&b.2).then_with(|| a.0.cmp(&b.0)))
                }
            }
            let victim = self
                .instances
                .get_mut(&playing[0].0)
                .expect("selected playing event");
            victim.state = EventState::Stopping;
            victim.stop_fade = definition.fade_out;
            victim.reset_parameters();
        }
        let instance = self.instance_mut(id)?;
        instance.state = EventState::Playing;
        instance.requested_start = Some(quantization);
        instance.start_sample = None;
        instance.last_sample = None;
        instance.timeline = instance.seek.unwrap_or(0.0);
        instance.played_seconds = 0.0;
        instance.initial_markers_sent = false;
        instance.pending_clip = None;
        instance.pending_layers.clear();
        instance.nested.pending = None;
        instance.spawned = 0;
        instance.next_spawn = 0.0;
        instance.key_off = false;
        instance.paused = false;
        instance.programmer_requested = false;
        instance.error = None;
        Ok(())
    }

    pub fn stop(&mut self, id: AudioEventId, fade: Fade) -> Result<(), AudioError> {
        if !fade.seconds.is_finite() || fade.seconds < 0.0 {
            return Err(invalid("invalid stop fade"));
        }
        let instance = self.instance_mut(id)?;
        if instance.state != EventState::Stopped {
            instance.state = EventState::Stopping;
            instance.stop_fade = fade;
            instance.reset_parameters();
        }
        Ok(())
    }
    pub fn stop_all(&mut self, fade: Fade) -> Result<(), AudioError> {
        fade.validate()?;
        for instance in self.instances.values_mut() {
            if instance.state != EventState::Stopped {
                instance.state = EventState::Stopping;
                instance.stop_fade = fade;
                instance.reset_parameters();
            }
        }
        Ok(())
    }
    pub fn key_off(&mut self, id: AudioEventId) -> Result<(), AudioError> {
        self.instance_mut(id)?.key_off = true;
        Ok(())
    }
    pub fn pause(&mut self, id: AudioEventId) -> Result<(), AudioError> {
        self.instance_mut(id)?.paused = true;
        Ok(())
    }
    pub fn resume(&mut self, id: AudioEventId) -> Result<(), AudioError> {
        self.instance_mut(id)?.paused = false;
        Ok(())
    }
    pub fn release(&mut self, id: AudioEventId) -> Result<(), AudioError> {
        let instance = self.instance_mut(id)?;
        if instance.is_runtime_owned() {
            return Err(invalid("a runtime-owned event cannot be released"));
        }
        instance.released = true;
        if matches!(instance.state, EventState::Created | EventState::Stopped) {
            self.instances.remove(&id);
        }
        Ok(())
    }
    pub fn set_volume(&mut self, id: AudioEventId, volume: f32) -> Result<(), AudioError> {
        if !volume.is_finite() || volume < 0.0 {
            return Err(invalid("volume must be finite and non-negative"));
        }
        self.instance_mut(id)?.volume = volume;
        Ok(())
    }
    pub fn set_pitch(&mut self, id: AudioEventId, pitch: f32) -> Result<(), AudioError> {
        if !pitch.is_finite() || pitch <= 0.0 {
            return Err(invalid("pitch must be finite and positive"));
        }
        self.instance_mut(id)?.pitch = pitch.clamp(1.0 / 16.0, 4.0);
        Ok(())
    }
    pub fn set_placement(
        &mut self,
        id: AudioEventId,
        placement: Placement,
    ) -> Result<(), AudioError> {
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        let valid = match placement {
            #[cfg(feature = "dimension-3d")]
            Placement::At3D(position) => position.is_finite(),
            #[cfg(feature = "dimension-2d")]
            Placement::At2D(position) => position.is_finite(),
            #[cfg(feature = "dimension-3d")]
            Placement::Attached3D(_) => true,
            #[cfg(feature = "dimension-2d")]
            Placement::Attached2D(_) => true,
        };
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        if !valid {
            return Err(invalid("event position must be finite"));
        }
        self.instance_mut(id)?.placement = Some(placement);
        Ok(())
    }
    pub fn set_programmer_clip(
        &mut self,
        id: AudioEventId,
        clip: &AudioClip,
    ) -> Result<(), AudioError> {
        let instance = self.instance_mut(id)?;
        if !matches!(
            instance.definition.instrument,
            Instrument::Programmer { .. }
        ) {
            return Err(invalid("event has no programmer instrument"));
        }
        if instance.spawned != 0 {
            return Err(invalid("programmer instrument already playing"));
        }
        instance.programmer_clip = Some(clip.clone());
        Ok(())
    }
    /// Move the timeline cursor to `seconds`. A playing event seeks its
    /// voices on the next update and its markers fire again from there; an
    /// event that has not started begins at that position. A position past
    /// the end of the clip ends the event.
    pub fn set_timeline_position(
        &mut self,
        id: AudioEventId,
        seconds: f64,
    ) -> Result<(), AudioError> {
        if !seconds.is_finite() || seconds < 0.0 {
            return Err(invalid("timeline position must be finite and non-negative"));
        }
        let instance = self.instance_mut(id)?;
        if matches!(
            instance.definition.instrument,
            Instrument::Scatterer { .. } | Instrument::Snapshot { .. } | Instrument::Command { .. }
        ) {
            return Err(invalid(
                "scatterer, snapshot and command events have no seekable timeline",
            ));
        }
        let child = instance.nested.child;
        if let Some(child) = child {
            self.set_timeline_position(child, seconds)?;
        }
        let instance = self.instance_mut(id)?;
        if child.is_none()
            && instance.spawned != 0
            && matches!(instance.state, EventState::Playing | EventState::Sustaining)
        {
            Self::request_transition(
                instance,
                super::transition_runtime::PendingTransition::new(
                    seconds,
                    Quantization::Immediate,
                    Fade::linear(0.002),
                    true,
                ),
            );
            instance.seek = None;
        } else {
            instance.seek = child.is_none().then_some(seconds);
        }
        instance.timeline = seconds;
        Ok(())
    }
    pub fn timeline_position(&self, id: AudioEventId) -> f64 {
        self.instance(id)
            .map_or(0.0, EventInstance::timeline_position)
    }
    pub fn drain_notices(&mut self) -> impl Iterator<Item = AudioNotice> + '_ {
        self.notices.drain_rust()
    }
    /// Queue a notice for managed scripts only; see `Notices::push_managed`.
    pub fn push_managed_notice(&mut self, notice: AudioNotice) {
        self.notices.push_managed(notice);
    }
    pub fn poll_managed_notice(&mut self) -> Option<AudioNotice> {
        self.notices.poll_managed()
    }
    pub fn dropped_notices(&self) -> u64 {
        self.notices.dropped()
    }

    pub(crate) fn record_dropped_notices(&mut self, count: u64) {
        self.notices.record_dropped(count);
    }
}

#[cfg(test)]
#[path = "../tests/event/runtime.rs"]
mod tests;
