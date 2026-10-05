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

impl AudioEvents {
    pub(super) fn start_referenced(
        &mut self,
        source: &EventInstance,
        definition: Arc<AudioEventDefinition>,
        reference: &str,
        parameters: &BTreeMap<String, f32>,
        start_at: Option<crate::ScheduledTime>,
    ) -> Result<AudioEventId, AudioError> {
        if source.nested.ancestors.len() >= 15
            || Arc::ptr_eq(&definition, &source.definition)
            || source
                .nested
                .ancestors
                .iter()
                .any(|ancestor| Arc::ptr_eq(ancestor, &definition))
        {
            return Err(invalid(
                "event reference cycle or depth greater than sixteen",
            ));
        }
        definition.validate()?;
        super::nested::parameters::validate(source, &definition, source.nested.inherit_parameters)?;
        for (name, value) in parameters {
            let parameter = definition
                .parameters
                .iter()
                .find(|parameter| &parameter.name == name)
                .ok_or_else(|| invalid("unknown event parameter override"))?;
            if parameter.flags.contains(ParameterFlags::GLOBAL) {
                return Err(invalid("event parameter overrides must be local"));
            }
            ParameterValue::new(parameter).set(parameter, *value)?;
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
            child.nested.inherited_bus = source.nested.inherit_bus.then(|| source.bus().to_owned());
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
            for name in new_globals {
                self.globals.remove(&name);
            }
            return Err(error);
        }
        let child_instance = self
            .instances
            .get_mut(&child)
            .expect("created referenced event");
        child_instance.nested.reference = reference.into();
        child_instance.start_at = start_at;
        child_instance.nested.ancestors = source.nested.ancestors.clone();
        child_instance
            .nested
            .ancestors
            .push(Arc::clone(&source.definition));
        Ok(child)
    }
}
