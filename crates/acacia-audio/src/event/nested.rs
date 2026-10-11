use std::sync::Arc;

use acacia_loader::{Handle, HandleState};

use super::parameter_value::invalid;
use super::{
    AudioEventDefinition, AudioEventId, AudioEvents, EventInstance, EventState, Instrument,
};
use crate::{AudioError, AudioMixer, Placement};

pub(super) mod parameters;
mod routing;
pub(super) mod storage;

#[derive(Default)]
pub(super) struct NestedState {
    pub inherit_parameters: bool,
    pub inherit_bus: bool,
    pub inherited_bus: Option<String>,
    pub inherited_parameters: crate::memory::buffer::DspBuffer<Option<f32>>,
    pub parent: Option<AudioEventId>,
    pub reference: String,
    pub child: Option<AudioEventId>,
    pub ancestors: crate::memory::buffer::DspBuffer<Arc<AudioEventDefinition>>,
    pub pending: Option<Handle<AudioEventDefinition>>,
    pub _reference_storage: Option<crate::memory::MemoryReservation>,
}

pub(super) struct InheritedControls {
    pub listeners: Option<crate::ListenerSelection>,
    pub ducking: super::ducking::DuckEnvelope,
    pub volume: f32,
    pub playback_rate: f32,
    pub tempo: f32,
    pub transpose_semitones: f32,
    pub paused: bool,
    pub placement: Option<Placement>,
}

impl Default for InheritedControls {
    fn default() -> Self {
        Self {
            listeners: None,
            ducking: Default::default(),
            volume: 1.0,
            playback_rate: 1.0,
            tempo: 1.0,
            transpose_semitones: 0.0,
            paused: false,
            placement: None,
        }
    }
}

impl AudioEvents {
    fn retire_child(&mut self, id: AudioEventId) {
        if let Some(child) = self.instances.remove(&id) {
            self.retired_definitions
                .insert_reserved(id, child.definition);
        }
    }

    #[cfg(feature = "ffi")]
    pub(crate) fn marker(&self, id: AudioEventId, index: u32) -> Option<&super::Marker> {
        self.instance(id)
            .filter(|instance| !instance.released)
            .map(|instance| instance.definition.as_ref())
            .or_else(|| self.retired_definitions.get(&id).map(Arc::as_ref))?
            .timeline
            .markers
            .get(index as usize)
    }

    /// The child is owned by this event. It can be controlled and queried, but
    /// only its parent may start or release it. None means it is not loaded yet.
    pub fn child(&self, id: AudioEventId) -> Result<Option<AudioEventId>, AudioError> {
        let instance = self
            .instance(id)
            .filter(|instance| !instance.released)
            .ok_or_else(|| invalid("unknown or released event"))?;
        Ok(instance.nested.child)
    }

    pub(super) fn voice_instance_mut(
        &mut self,
        id: AudioEventId,
    ) -> Result<&mut EventInstance, AudioError> {
        let instance = self.instance_mut(id)?;
        if matches!(
            instance.definition.instrument,
            Instrument::Nested { .. } | Instrument::Snapshot { .. } | Instrument::Command { .. }
        ) {
            return Err(invalid("this instrument has no voices to configure"));
        }
        Ok(instance)
    }

    pub(super) fn update_nested(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        mixer: &mut AudioMixer,
        resolve: &mut impl FnMut(&str) -> Result<Handle<AudioEventDefinition>, AudioError>,
    ) -> Result<(), AudioError> {
        if matches!(instance.state, EventState::Created | EventState::Stopped) {
            return Ok(());
        }
        if instance.state == EventState::Stopping {
            if let Some(child_id) = instance.nested.child {
                if self.state(child_id) != EventState::Stopped {
                    self.stop(child_id, instance.stop_fade)?;
                    return Ok(());
                }
                self.retire_child(child_id);
                instance.nested.child = None;
            }
            self.finish_instance(id, instance);
            return Ok(());
        }
        if instance.nested.child.is_none() {
            if instance.paused() {
                return Ok(());
            }
            let Instrument::Nested {
                event, parameters, ..
            } = &instance.definition.instrument
            else {
                unreachable!()
            };
            if instance.nested.pending.is_none() {
                instance.nested.pending = Some(resolve(event)?);
            }
            let handle = instance
                .nested
                .pending
                .as_ref()
                .expect("resolved child handle");
            if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
                return Err(AudioError::InvalidEvent(handle.error().map_or_else(
                    || "nested event asset is missing".into(),
                    |error| error.to_string(),
                )));
            }
            let Some(definition) = handle.get() else {
                return Ok(());
            };
            let child = self.start_referenced(
                instance,
                definition,
                event,
                parameters,
                instance.start_at.clone(),
            )?;
            let child_instance = self.instances.get_mut(&child).expect("created child");
            child_instance.nested.parent = Some(id);
            instance.nested.child = Some(child);
            instance.nested.pending = None;
            instance.spawned = 1;
        }
        let child_id = instance.nested.child.expect("created nested event");
        if let Some(seconds) = instance.seek {
            self.set_timeline_position(child_id, seconds)?;
            instance.seek = None;
        }
        let (volume, playback_rate) = self.apply_automation(instance, mixer)?;
        let time_stretch = self.effective_time_stretch(instance);
        let child = self
            .instances
            .get_mut(&child_id)
            .expect("parent retains its child");
        parameters::apply(instance, child);
        child.inherited = InheritedControls {
            listeners: instance.listener_override(),
            ducking: instance.ducking_envelope(self.concurrency.lock().clock.current_samples()),
            volume,
            playback_rate,
            tempo: time_stretch.tempo,
            transpose_semitones: time_stretch.transpose_semitones,
            paused: instance.paused(),
            placement: instance.inherited.placement.or(instance.placement),
        };
        if child.inherited.placement.is_some() {
            child.position = instance.position;
        }
        let speed = if child.inherited.placement.is_some() {
            instance.builtins[3]
        } else {
            child.builtins[3]
        };
        child.refresh_listener_builtins(&self.concurrency.lock().listeners, speed);
        if instance.key_off && !child.key_off {
            child.key_off_modulators();
        }
        Ok(())
    }

    pub(super) fn refresh_nested(&mut self, id: AudioEventId, instance: &mut EventInstance) {
        let Some(child_id) = instance.nested.child else {
            return;
        };
        let Some(child) = self.instances.get(&child_id) else {
            return;
        };
        let state = child.state;
        instance.last_transition = child.last_transition.clone();
        instance.timeline = child.timeline_position();
        instance.start_at = child.start_at.clone();
        let delta = (child.played_seconds - instance.played_seconds).max(0.0);
        instance.played_seconds = child.played_seconds;
        for value in &mut instance.parameters {
            value.advance(delta as f32);
        }
        if let Some(error) = &child.error {
            instance.error = Some(error.clone());
        }
        if state == EventState::Stopped {
            self.retire_child(child_id);
            instance.nested.child = None;
            self.finish_instance(id, instance);
        } else if instance.state != EventState::Stopping {
            instance.state = if state == EventState::Sustaining {
                EventState::Sustaining
            } else {
                EventState::Playing
            };
        }
    }
}
