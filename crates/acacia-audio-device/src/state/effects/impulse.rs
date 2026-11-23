use super::*;
use crate::mixer::control::EffectLoadState;
use crate::{
    mixer::control::impulse_response::PendingImpulse,
    mixer::control::impulse_response::next_pending,
};
use acacia_audio_core::AudioClip;
use acacia_audio_mixer::dsp::chain::impulse_response::prepare_impulse_clip;
use acacia_audio_mixer::dsp::chain::parameters::PreparedEffectInternal;
use acacia_loader::Handle;

impl AudioState {
    pub(in crate::state) fn queue_voice_impulse(
        &mut self,
        voice: VoiceId,
        slot: usize,
        config: &DspEffectConfig,
    ) {
        self.pending_voice_impulses.remove(&(voice.0, slot));
        if let DspEffectConfig::ConvolutionReverb { ir, .. } = config {
            let state = if ir.is_empty() {
                EffectLoadState::NeedsImpulse
            } else {
                match PendingImpulse::new(config, self.banks()) {
                    Ok(pending) => {
                        self.pending_voice_impulses.insert((voice.0, slot), pending);
                        EffectLoadState::Loading
                    }
                    Err(error) => {
                        self.set_voice_effect_load_error(voice, slot, &error);
                        return;
                    }
                }
            };
            self.set_voice_effect_load_state(voice, slot, state);
        }
    }

    pub fn update_impulse_responses(
        &mut self,
        mut resolve: impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
    ) {
        let banks = self.banks().clone();
        let mut resolve = |reference: &str| {
            banks
                .resolve(reference)
                .unwrap_or_else(|| resolve(reference))
        };
        self.update_voice_presets(&mut resolve);
        let (limits, rate) = self.effect_format();
        let layout = self
            .mix_layout()
            .unwrap_or_else(|| self.runtime_config.resolved_mix_layout(2));
        let mut after = None;
        while let Some(key @ (id, slot)) = next_pending(&self.pending_voice_impulses, after) {
            after = Some(key);
            let mut pending = self
                .pending_voice_impulses
                .remove(&key)
                .expect("pending voice impulse");
            let voice = VoiceId(id);
            let Some(handle) = self.effect_handle(voice, slot) else {
                continue;
            };
            match pending.prepare(limits, rate, &layout, &self.memory(), &mut resolve) {
                Ok(Some(effect)) => match self.submit_voice_impulse(handle, effect) {
                    Ok(()) => self.set_voice_effect_load_state(voice, slot, EffectLoadState::Ready),
                    Err(effect) => {
                        pending.retry(effect);
                        self.pending_voice_impulses.insert(key, pending);
                    }
                },
                Ok(None) => {
                    self.pending_voice_impulses.insert(key, pending);
                }
                Err(error) => self.set_voice_effect_load_error(voice, slot, &error),
            }
        }
    }

    pub fn set_impulse_response(
        &mut self,
        handle: EffectHandle,
        clip: &AudioClip,
    ) -> Result<(), AudioError> {
        let voice = self.validate_effect(handle)?;
        if self.tracked_voices[&voice].effects[handle.slot]
            .as_ref()
            .expect("validated effect")
            .kind
            != DspEffectKind::ConvolutionReverb
        {
            return Err(invalid(
                "effect",
                "impulse response requires a convolution effect",
            ));
        }
        let (limits, rate) = self.effect_format();
        let config = DspEffectConfig::for_kind(DspEffectKind::ConvolutionReverb)?;
        let layout = self
            .mix_layout()
            .unwrap_or_else(|| self.runtime_config.resolved_mix_layout(2));
        let effect = prepare_impulse_clip(&config, clip, limits, rate, &layout, &self.memory())?;
        self.submit_voice_impulse(handle, effect)
            .map_err(|_| AudioError::CommandQueueFull)?;
        self.pending_voice_impulses.remove(&(voice.0, handle.slot));
        self.set_voice_effect_load_state(voice, handle.slot, EffectLoadState::Ready);
        Ok(())
    }

    fn submit_voice_impulse(
        &self,
        handle: EffectHandle,
        mut effect: acacia_audio_mixer::dsp::chain::PreparedEffect,
    ) -> Result<(), acacia_audio_mixer::dsp::chain::PreparedEffect> {
        let EffectTarget::Voice(voice) = handle.target else {
            return Err(effect);
        };
        let Some(control) = self
            .tracked_voices
            .get(&voice)
            .and_then(|voice| voice.effects.get(handle.slot))
            .and_then(Option::as_ref)
            .filter(|control| control.generation == handle.generation)
        else {
            return Err(effect);
        };
        for (index, value) in control.values.iter().enumerate() {
            effect.set_param(index, value.borrowed());
        }
        self.command_sink()
            .try_send(AudioCommand::SetVoiceEffect {
                voice_id: voice,
                slot: handle.slot,
                effect: Some(acacia_audio_mixer::dsp::chain::PreparedEffect::reload(
                    effect,
                )),
                bypass: control.bypass,
            })
            .map_err(|command| match command {
                AudioCommand::SetVoiceEffect {
                    effect: Some(effect),
                    ..
                } => effect,
                _ => unreachable!("refused command preserves its payload"),
            })
    }

    fn set_voice_effect_load_error(&mut self, voice: VoiceId, slot: usize, error: &AudioError) {
        if let Some(effect) = self
            .tracked_voices
            .get_mut(&voice)
            .and_then(|voice| voice.effects[slot].as_mut())
        {
            effect.set_load_error(error);
        }
    }

    fn set_voice_effect_load_state(&mut self, voice: VoiceId, slot: usize, state: EffectLoadState) {
        if let Some(effect) = self
            .tracked_voices
            .get_mut(&voice)
            .and_then(|voice| voice.effects[slot].as_mut())
        {
            effect.set_load_state(state);
        }
    }
}
