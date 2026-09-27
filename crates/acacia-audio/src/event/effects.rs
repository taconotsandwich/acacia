use super::{AudioEventId, AudioEvents};
use crate::{AudioError, AudioState, DspEffectKind, EffectPreset, VoiceId};

fn invalid() -> AudioError {
    AudioError::InvalidParameter {
        name: "event effect",
        reason: "unknown effect slot or parameter, or non-finite value",
    }
}

impl AudioEvents {
    fn event_effects(&self, event: AudioEventId) -> Result<&[EffectPreset], AudioError> {
        self.instance(event)
            .filter(|instance| !instance.is_released())
            .map(|instance| instance.effects.as_slice())
            .ok_or_else(|| super::parameter_value::invalid("unknown or released event"))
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
            .effect
            .kind())
    }

    /// Read the desired base value, before modulation. Edits survive stop/start
    /// and reach current voices on update, retrying commands under queue pressure.
    pub fn effect_param(
        &self,
        event: AudioEventId,
        slot: usize,
        index: usize,
    ) -> Result<f32, AudioError> {
        Ok(self
            .event_effects(event)?
            .get(slot)
            .and_then(|effect| effect.parameters.get(index))
            .ok_or_else(invalid)?
            .1)
    }

    pub fn set_effect_param(
        &mut self,
        event: AudioEventId,
        slot: usize,
        index: usize,
        value: f32,
    ) -> Result<(), AudioError> {
        if !value.is_finite() {
            return Err(invalid());
        }
        let effect = self
            .voice_instance_mut(event)?
            .effects
            .get_mut(slot)
            .ok_or_else(invalid)?;
        let value = crate::dsp::clamp_param(effect.effect.kind().params(), index, value.into())
            .ok_or_else(invalid)?;
        effect.parameters.get_mut(index).ok_or_else(invalid)?.1 = value;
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
    desired: &[EffectPreset],
    audio: &mut AudioState,
) -> Result<(), AudioError> {
    for (slot, effect) in desired.iter().enumerate() {
        let handle = audio.effect_handle(voice, slot).ok_or_else(invalid)?;
        if audio.effect_kind(handle) != Some(effect.effect.kind()) {
            return Err(invalid());
        }
        for &(index, value) in &effect.parameters {
            if audio
                .effect_param(handle, index)
                .and_then(|value| value.float())
                != Some(value)
            {
                audio.set_effect_param(handle, index, value)?;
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
