use super::*;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_core::AudioClip;
use acacia_audio_mixer::effects::chain::impulse_response::prepare_impulse_clip;
use acacia_audio_mixer::effects::chain::parameters::PreparedEffectInternal;
use acacia_audio_mixer_control::control::AudioEffectLoadState;
use acacia_audio_mixer_control::control::impulse_response::{PendingImpulse, next_pending};
use acacia_loader::Handle;

impl AudioState {
    pub(in crate::state) fn queue_voice_impulse(
        &mut self,
        voice: AudioVoiceId,
        slot: usize,
        config: &AudioEffectConfig,
    ) {
        self.pending_voice_impulses.remove(&(voice.raw(), slot));
        if let AudioEffectConfig::ConvolutionReverb { ir, .. } = config {
            let state = if ir.is_empty() {
                AudioEffectLoadState::NeedsImpulse
            } else {
                match PendingImpulse::new(config, self.banks()) {
                    Ok(pending) => {
                        self.pending_voice_impulses.insert((voice.raw(), slot), pending);
                        AudioEffectLoadState::Loading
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

    pub fn update_impulse_responses(&mut self, mut resolve: impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>) {
        let banks = self.banks().clone();
        let mut resolve = |reference: &str| banks.resolve(reference).unwrap_or_else(|| resolve(reference));
        self.update_voice_presets(&mut resolve);
        let (limits, rate) = self.effect_format();
        let layout = self
            .mix_layout()
            .unwrap_or_else(|| self.runtime_config.resolved_mix_layout(2));
        let mut after = None;
        while let Some(key @ (id, slot)) = next_pending(&self.pending_voice_impulses, after) {
            after = Some(key);
            let mut pending = self.pending_voice_impulses.remove(&key).expect("pending voice impulse");
            let voice = AudioVoiceId::from_raw(id);
            let Some(handle) = self.effect_handle(voice, slot) else {
                continue;
            };
            match pending.prepare(limits, rate, &layout, &self.memory(), &mut resolve) {
                Ok(Some(effect)) => match self.submit_voice_impulse(handle, effect) {
                    Ok(()) => self.set_voice_effect_load_state(voice, slot, AudioEffectLoadState::Ready),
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

    pub fn set_impulse_response(&mut self, handle: AudioEffect, clip: &AudioClip) -> Result<(), AudioError> {
        let voice = self.validate_effect(handle)?;
        if self.tracked_voices[&voice].effects[handle.slot()]
            .as_ref()
            .expect("validated effect")
            .kind
            != AudioEffectKind::ConvolutionReverb
        {
            return Err(invalid("effect", "impulse response requires a convolution effect"));
        }
        let (limits, rate) = self.effect_format();
        let config = AudioEffectConfig::for_kind(AudioEffectKind::ConvolutionReverb)?;
        let layout = self
            .mix_layout()
            .unwrap_or_else(|| self.runtime_config.resolved_mix_layout(2));
        let effect = prepare_impulse_clip(&config, clip, limits, rate, &layout, &self.memory())?;
        self.submit_voice_impulse(handle, effect)
            .map_err(|_| AudioError::CommandQueueFull)?;
        self.pending_voice_impulses.remove(&(voice.raw(), handle.slot()));
        self.set_voice_effect_load_state(voice, handle.slot(), AudioEffectLoadState::Ready);
        Ok(())
    }

    fn submit_voice_impulse(
        &self,
        handle: AudioEffect,
        mut effect: acacia_audio_mixer::effects::chain::PreparedEffect,
    ) -> Result<(), acacia_audio_mixer::effects::chain::PreparedEffect> {
        let AudioEffectTargetKind::Voice(voice) = handle.target_kind() else {
            return Err(effect);
        };
        let Some(control) = self
            .tracked_voices
            .get(&voice)
            .and_then(|voice| voice.effects.get(handle.slot()))
            .and_then(Option::as_ref)
            .filter(|control| control.generation == handle.generation())
        else {
            return Err(effect);
        };
        for (index, value) in control.values.iter().enumerate() {
            effect.set_param(index, value.borrowed());
        }
        self.command_sink()
            .try_send(AudioCommand::SetVoiceEffect {
                voice_id: voice,
                slot: handle.slot(),
                effect: Some(acacia_audio_mixer::effects::chain::PreparedEffect::reload(effect)),
                bypass: control.bypass,
            })
            .map_err(|command| match command {
                AudioCommand::SetVoiceEffect {
                    effect: Some(effect), ..
                } => effect,
                _ => unreachable!("refused command preserves its payload"),
            })
    }

    fn set_voice_effect_load_error(&mut self, voice: AudioVoiceId, slot: usize, error: &AudioError) {
        if let Some(effect) = self
            .tracked_voices
            .get_mut(&voice)
            .and_then(|voice| voice.effects[slot].as_mut())
        {
            effect.set_load_error(error);
        }
    }

    fn set_voice_effect_load_state(&mut self, voice: AudioVoiceId, slot: usize, state: AudioEffectLoadState) {
        if let Some(effect) = self
            .tracked_voices
            .get_mut(&voice)
            .and_then(|voice| voice.effects[slot].as_mut())
        {
            effect.set_load_state(state);
        }
    }
}
