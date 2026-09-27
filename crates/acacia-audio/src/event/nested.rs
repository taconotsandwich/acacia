use std::sync::Arc;

use acacia_loader::{Handle, HandleState};

use super::parameter_value::invalid;
use super::{
    AudioEventDefinition, AudioEventId, AudioEvents, EventInstance, EventState, Instrument,
    ParameterFlags,
};
use crate::{AudioError, AudioMixer, Placement};

#[derive(Default)]
pub(super) struct NestedState {
    pub parent: Option<AudioEventId>,
    pub reference: String,
    pub child: Option<AudioEventId>,
    pub ancestors: Vec<Arc<AudioEventDefinition>>,
    pub pending: Option<Handle<AudioEventDefinition>>,
}

pub(super) struct InheritedControls {
    pub volume: f32,
    pub pitch: f32,
    pub paused: bool,
    pub placement: Option<Placement>,
}

impl Default for InheritedControls {
    fn default() -> Self {
        Self {
            volume: 1.0,
            pitch: 1.0,
            paused: false,
            placement: None,
        }
    }
}

impl AudioEvents {
    fn retire_child(&mut self, id: AudioEventId) {
        if let Some(child) = self.instances.remove(&id) {
            self.retired_definitions.insert(id, child.definition);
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
            Instrument::Nested { .. } | Instrument::Snapshot { .. }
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
            let Instrument::Nested { event, parameters } = &instance.definition.instrument else {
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
            if instance.nested.ancestors.len() >= 15
                || Arc::ptr_eq(&definition, &instance.definition)
                || instance
                    .nested
                    .ancestors
                    .iter()
                    .any(|ancestor| Arc::ptr_eq(ancestor, &definition))
            {
                return Err(invalid("nested event cycle or depth greater than sixteen"));
            }
            definition.validate()?;
            for (name, value) in parameters {
                let parameter = definition
                    .parameters
                    .iter()
                    .find(|parameter| &parameter.name == name)
                    .ok_or_else(|| invalid("unknown nested parameter override"))?;
                if parameter.flags.contains(ParameterFlags::GLOBAL) {
                    return Err(invalid("nested parameter overrides must be local"));
                }
                let mut current = super::parameter_value::ParameterValue::new(parameter);
                current.set(parameter, *value)?;
            }
            let new_globals: Vec<_> = definition
                .parameters
                .iter()
                .filter(|parameter| {
                    parameter.flags.contains(ParameterFlags::GLOBAL)
                        && !self.globals.contains_key(&parameter.name)
                })
                .map(|parameter| parameter.name.clone())
                .collect();
            let child = self.create(definition)?;
            if let Err(error) = self.start(
                child,
                instance
                    .requested_start
                    .unwrap_or(crate::Quantization::Immediate),
            ) {
                self.instances.remove(&child);
                for name in new_globals {
                    self.globals.remove(&name);
                }
                return Err(error);
            }
            for (name, value) in parameters {
                self.set_parameter(child, name, *value)?;
            }
            let child_instance = self.instances.get_mut(&child).expect("created child");
            child_instance.nested.parent = Some(id);
            child_instance.nested.reference.clone_from(event);
            child_instance.nested.ancestors = instance.nested.ancestors.clone();
            child_instance
                .nested
                .ancestors
                .push(Arc::clone(&instance.definition));
            instance.nested.child = Some(child);
            instance.nested.pending = None;
            instance.spawned = 1;
        }
        let child_id = instance.nested.child.expect("created nested event");
        if let Some(seconds) = instance.seek {
            self.set_timeline_position(child_id, seconds)?;
            instance.seek = None;
        }
        let (volume, pitch) = self.apply_automation(instance, mixer)?;
        let child = self
            .instances
            .get_mut(&child_id)
            .expect("parent retains its child");
        child.inherited = InheritedControls {
            volume,
            pitch,
            paused: instance.paused(),
            placement: instance.inherited.placement.or(instance.placement),
        };
        if child.inherited.placement.is_some() {
            child.position = instance.position;
            child.builtins = instance.builtins;
        }
        child.key_off |= instance.key_off;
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
        instance.timeline = child.timeline;
        instance.start_sample = child.start_sample;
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
