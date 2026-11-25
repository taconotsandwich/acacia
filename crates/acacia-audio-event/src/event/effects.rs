use super::AudioEvents;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory, VoiceId};
use acacia_audio_device::AudioState;
use acacia_audio_effects::{
    dsp::DspEffectKind, dsp::DspParam, dsp::DspValue, dsp::PreparedDspValue,
};
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_source_graph::{EffectPresetDefinitionInternal, PresetParameters};
use acacia_audio_voice::voice::modulation::ModulatorInternal;

pub(super) struct EventEffect {
    pub(super) schema: PresetParameters,
    pub(super) values: DspBuffer<PreparedDspValue>,
    pub(super) bypass: bool,
}

fn invalid() -> AudioError {
    AudioError::InvalidParameter {
        name: "event effect",
        reason: "unknown effect slot or parameter, or invalid typed value",
    }
}

pub(super) fn prepare(
    definition: &AudioEventDefinition,
    processors: &acacia_audio_device::processor::AudioProcessors,
    memory: &AudioMemory,
) -> Result<DspBuffer<EventEffect>, AudioError> {
    if definition.effects.len() > acacia_audio_effects::MAX_EFFECTS {
        return Err(invalid());
    }
    let mut schemas: [Option<PresetParameters>; acacia_audio_effects::MAX_EFFECTS] =
        std::array::from_fn(|_| None);
    for (slot, effect) in definition.effects.iter().enumerate() {
        schemas[slot] = Some(effect.resolve_parameters(Some(
            processors as &dyn acacia_audio_source_graph::DspLookup,
        ))?);
    }
    for modulator in &definition.modulators {
        modulator.validate_custom_target(|slot| {
            schemas
                .get(slot)?
                .as_ref()
                .filter(|schema| schema.kind() == DspEffectKind::Custom)
                .map(PresetParameters::descriptors)
        })?;
    }
    DspBuffer::try_from_fn(definition.effects.len(), memory, |slot| {
        let preset = &definition.effects[slot];
        let schema = schemas[slot].take().expect("validated effect schema");
        let values = DspBuffer::try_from_fn(schema.descriptors().len(), memory, |index| {
            preset
                .initial_value(index, &schema.descriptors()[index])?
                .prepare(memory)
        })?;
        Ok(EventEffect {
            schema,
            values,
            bypass: preset.bypass,
        })
    })
}

impl AudioEvents {
    fn event_effects(&self, event: AudioEventId) -> Result<&[EventEffect], AudioError> {
        self.instance(event)
            .filter(|instance| !instance.is_released())
            .map(|instance| instance.effects.as_ref())
            .ok_or_else(|| {
                acacia_audio_event_model::parameter_value::invalid("unknown or released event")
            })
    }

    pub fn effect_count(&self, event: AudioEventId) -> Result<usize, AudioError> {
        Ok(self.event_effects(event)?.len())
    }

    pub fn effect_kind(
        &self,
        event: AudioEventId,
        slot: usize,
    ) -> Result<DspEffectKind, AudioError> {
        Ok(self
            .event_effects(event)?
            .get(slot)
            .ok_or_else(invalid)?
            .schema
            .kind())
    }

    pub fn effect_param_count(
        &self,
        event: AudioEventId,
        slot: usize,
    ) -> Result<usize, AudioError> {
        Ok(self
            .event_effects(event)?
            .get(slot)
            .ok_or_else(invalid)?
            .values
            .len())
    }

    pub fn effect_param_info(
        &self,
        event: AudioEventId,
        slot: usize,
        index: usize,
    ) -> Result<&DspParam, AudioError> {
        self.event_effects(event)?
            .get(slot)
            .and_then(|effect| effect.schema.descriptors().get(index))
            .ok_or_else(invalid)
    }

    /// Desired base value before modulation. Values survive stop/start and are
    /// retried on current voices after command queue pressure subsides.
    pub fn effect_param(
        &self,
        event: AudioEventId,
        slot: usize,
        index: usize,
    ) -> Result<DspValue<'_>, AudioError> {
        Ok(self
            .event_effects(event)?
            .get(slot)
            .and_then(|effect| effect.values.get(index))
            .ok_or_else(invalid)?
            .borrowed())
    }

    pub fn set_effect_param<'a>(
        &mut self,
        event: AudioEventId,
        slot: usize,
        index: usize,
        value: impl Into<DspValue<'a>>,
    ) -> Result<(), AudioError> {
        let value = self
            .effect_param_info(event, slot, index)?
            .clamp(value.into())?
            .prepare(&self.memory)?;
        self.voice_instance_mut(event)?.effects[slot].values[index] = value;
        Ok(())
    }

    pub fn effect_bypass(&self, event: AudioEventId, slot: usize) -> Result<bool, AudioError> {
        Ok(self
            .event_effects(event)?
            .get(slot)
            .ok_or_else(invalid)?
            .bypass)
    }

    pub fn set_effect_bypass(
        &mut self,
        event: AudioEventId,
        slot: usize,
        bypass: bool,
    ) -> Result<(), AudioError> {
        self.voice_instance_mut(event)?
            .effects
            .get_mut(slot)
            .ok_or_else(invalid)?
            .bypass = bypass;
        Ok(())
    }
}

pub(super) fn sync_effects(
    voice: VoiceId,
    desired: &[EventEffect],
    audio: &mut AudioState,
) -> Result<(), AudioError> {
    for (slot, effect) in desired.iter().enumerate() {
        let handle = audio.effect_handle(voice, slot).ok_or_else(invalid)?;
        if audio.effect_kind(handle) != Some(effect.schema.kind()) {
            return Err(invalid());
        }
        for (index, value) in effect.values.iter().enumerate() {
            if audio.effect_param(handle, index).as_ref() != Some(&value.borrowed()) {
                audio.set_effect_param(handle, index, value.borrowed())?;
            }
        }
        if audio
            .effect(handle)
            .is_some_and(|current| current.bypass != effect.bypass)
        {
            audio.set_effect_bypass(handle, effect.bypass)?;
        }
    }
    Ok(())
}
