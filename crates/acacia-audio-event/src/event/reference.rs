use acacia_audio_device::event::reference::MAX_EVENT_NESTING;
use acacia_audio_device::event::reference::REFUSED_NESTING;
use std::collections::BTreeMap;
use std::sync::Arc;

use super::{AudioEvents, EventInstance};
use acacia_audio_core::AudioError;
use acacia_audio_device::AudioEventDefinition;
use acacia_audio_device::event::parameter_value::invalid;
use acacia_audio_mixer::clock::Quantization;
use acacia_audio_mixer::{event::AudioEventId, event::parameter::ParameterFlags};

/// Refuse to nest an event under itself.
pub(super) fn refuse_cycle(
    source: &EventInstance,
    definition: &Arc<AudioEventDefinition>,
) -> Result<(), AudioError> {
    if Arc::ptr_eq(definition, &source.definition)
        || source
            .nested
            .ancestors
            .iter()
            .any(|ancestor| Arc::ptr_eq(ancestor, definition))
    {
        return Err(invalid(REFUSED_NESTING));
    }
    Ok(())
}

impl AudioEvents {
    pub(super) fn start_referenced(
        &mut self,
        source: &EventInstance,
        definition: Arc<AudioEventDefinition>,
        reference: &str,
        parameters: &BTreeMap<String, f32>,
        start_at: Option<acacia_audio_mixer::clock::ScheduledTime>,
    ) -> Result<AudioEventId, AudioError> {
        refuse_cycle(source, &definition)?;
        self.start_reference(source, definition, reference, parameters, start_at)
    }

    /// `start_referenced` without the cycle check, for a transition that hands
    /// over to the event it may have come from. Nothing nests under the source
    /// here, so depth stays bounded and only a cycle-free caller may use it.
    pub(super) fn start_reference(
        &mut self,
        source: &EventInstance,
        definition: Arc<AudioEventDefinition>,
        reference: &str,
        parameters: &BTreeMap<String, f32>,
        start_at: Option<acacia_audio_mixer::clock::ScheduledTime>,
    ) -> Result<AudioEventId, AudioError> {
        // The child nests below the source, which nests below its ancestors.
        if source.nested.ancestors.len() + 2 > MAX_EVENT_NESTING {
            return Err(invalid(REFUSED_NESTING));
        }
        definition.validate()?;
        super::nested::parameters::validate(source, &definition, source.nested.inherit_parameters)?;
        for (name, value) in parameters {
            definition.validate_override(name, *value)?;
        }
        let prepared = super::nested::storage::PreparedReference::new(
            source,
            &definition,
            reference,
            &self.memory,
        )?;
        let new_globals = acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
            definition.parameters.len(),
            &self.memory,
            |index| {
                let parameter = &definition.parameters[index];
                Ok(parameter
                    .flags
                    .intersects(ParameterFlags::GLOBAL | ParameterFlags::OWNER)
                    && !self.globals.contains_key(&parameter.name))
            },
        )?;
        let child = self.create(Arc::clone(&definition))?;
        prepared.install(
            &mut self
                .instances
                .get_mut(&child)
                .expect("created child")
                .nested,
        );
        self.set_concurrency_owner(child, source.concurrency_owner)?;
        for (name, value) in parameters {
            self.set_parameter(child, name, *value)?;
        }
        if matches!(
            source.definition.instrument,
            acacia_audio_device::Instrument::Nested { .. }
        ) {
            let time_stretch = self.effective_time_stretch(source);
            let child = self.instances.get_mut(&child).expect("created child");
            super::nested::parameters::apply(source, child);
            child.inherited = super::nested::InheritedControls {
                listeners: source.listener_override(),
                ducking: source.ducking_envelope(self.concurrency.lock().clock.current_samples()),
                volume: (f64::from(source.volume) * f64::from(source.inherited.volume))
                    .min(f64::from(f32::MAX)) as f32,
                playback_rate: (source.playback_rate * source.inherited.playback_rate)
                    .clamp(1.0 / 16.0, 4.0),
                paused: source.paused(),
                tempo: time_stretch.tempo,
                transpose_semitones: time_stretch.transpose_semitones,
                placement: source.inherited.placement.or(source.placement),
            };
            child.position = source.position;
            child.refresh_listener_builtins(&self.concurrency.lock().listeners, source.builtins[3]);
        }
        if let Err(error) = self.start_with_residency(
            child,
            source.requested_start.unwrap_or(Quantization::Immediate),
            &source.bank_leases,
        ) {
            self.instances.remove(&child);
            for (parameter, created) in definition.parameters.iter().zip(new_globals.iter()) {
                if *created {
                    self.globals.remove(&parameter.name);
                }
            }
            return Err(error);
        }
        let child_instance = self
            .instances
            .get_mut(&child)
            .expect("created referenced event");
        child_instance.start_at = start_at;
        Ok(child)
    }
}

#[cfg(test)]
#[path = "../tests/event/reference.rs"]
pub(crate) mod tests;
