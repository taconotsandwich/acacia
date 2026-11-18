use std::{collections::BTreeMap, sync::Arc};

use super::parameter_value::{ParameterValue, invalid};
use super::{AudioEventDefinition, AudioEventId, AudioEvents, EventInstance, ParameterFlags};
use crate::{AudioError, Quantization};

pub(super) fn validate_overrides(parameters: &BTreeMap<String, f32>) -> Result<(), AudioError> {
    if parameters.len() > 64
        || parameters
            .iter()
            .any(|(name, value)| name.is_empty() || !value.is_finite())
    {
        return Err(invalid(
            "event overrides require at most 64 named finite values",
        ));
    }
    Ok(())
}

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
        return Err(invalid(
            "event reference cycle or depth greater than sixteen",
        ));
    }
    Ok(())
}

impl AudioEventDefinition {
    /// Whether an event that starts this one may set its parameter `name` to
    /// `value`. A start that may not is refused, so nothing plays.
    pub fn validate_override(&self, name: &str, value: f32) -> Result<(), AudioError> {
        let parameter = self
            .parameters
            .iter()
            .find(|parameter| parameter.name == name)
            .ok_or_else(|| invalid("unknown event parameter override"))?;
        if parameter
            .flags
            .intersects(ParameterFlags::GLOBAL | ParameterFlags::OWNER)
        {
            return Err(invalid("event parameter overrides must be local"));
        }
        ParameterValue::new(parameter).set(parameter, value)
    }
}

impl AudioEvents {
    pub(super) fn start_referenced(
        &mut self,
        source: &EventInstance,
        definition: Arc<AudioEventDefinition>,
        reference: &str,
        parameters: &BTreeMap<String, f32>,
        start_at: Option<crate::ScheduledTime>,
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
        start_at: Option<crate::ScheduledTime>,
    ) -> Result<AudioEventId, AudioError> {
        if source.nested.ancestors.len() >= 15 {
            return Err(invalid(
                "event reference cycle or depth greater than sixteen",
            ));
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
        let new_globals = crate::memory::buffer::DspBuffer::try_from_fn(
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
            super::Instrument::Nested { .. }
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
