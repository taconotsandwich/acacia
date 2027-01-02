use super::{AudioState, TrackedVoice};
use acacia_audio_clock::AudioEffect;
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_clock::AudioEffectTargetKind;
use acacia_audio_core::RenderLimits;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioError, AudioVoiceId};
use acacia_audio_effects::MAX_EFFECTS;
use acacia_audio_effects::cost::CpuCost;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_effects::effects::AudioEffectKind;
use acacia_audio_effects::effects::AudioEffectProcessor;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioConfigInternal;
use acacia_audio_mixer::effects::chain::preparation::PreparedEffectInternal;
use acacia_audio_mixer::mixer::topology::config::GraphLayoutInternal;
use acacia_audio_mixer_control::control::EffectControl;
use acacia_audio_mixer_control::control::effect_control::EffectControlInternal as _;
use acacia_audio_voice::voice::monitor::AudioVoiceMonitorInternal;

impl AudioState {
    fn effect_voice(&self, voice: AudioVoiceId) -> Option<&TrackedVoice> {
        self.tracked_voices
            .get(&voice)
            .filter(|voice| !voice.monitor.read().state.is_terminal())
    }

    pub fn effect_handle(&self, voice: AudioVoiceId, slot: usize) -> Option<AudioEffect> {
        let effect = self.effect_voice(voice)?.effects.get(slot)?.as_ref()?;
        Some(AudioEffect::from_parts(
            AudioEffectTargetKind::Voice(voice),
            slot,
            effect.generation,
        ))
    }

    pub fn effect(&self, handle: AudioEffect) -> Option<&EffectControl> {
        let AudioEffectTargetKind::Voice(voice) = handle.target_kind() else {
            return None;
        };
        let effect = self.effect_voice(voice)?.effects.get(handle.slot())?.as_ref()?;
        (effect.generation == handle.generation()).then_some(effect)
    }

    fn validate_effect(&self, handle: AudioEffect) -> Result<AudioVoiceId, AudioError> {
        self.effect(handle)
            .ok_or_else(|| invalid("effect", "effect handle is stale or belongs to another target"))?;
        let AudioEffectTargetKind::Voice(voice) = handle.target_kind() else {
            unreachable!()
        };
        Ok(voice)
    }

    /// Zero-based processing position, independent of the handle's storage slot.
    pub fn effect_position(&self, handle: AudioEffect) -> Option<usize> {
        let voice = self.validate_effect(handle).ok()?;
        self.effect_voice(voice)?.effect_order.position(handle.slot())
    }

    /// Move to a zero-based position within the occupied chain. The handle,
    /// processor history, bypass, parameter bindings and meters are preserved.
    pub fn move_effect(&mut self, handle: AudioEffect, position: usize) -> Result<(), AudioError> {
        let voice = self.validate_effect(handle)?;
        let mut order = self.tracked_voices[&voice].effect_order;
        order.move_to(handle.slot(), position)?;
        self.command_sink().send(AudioCommand::MoveEffect {
            target: handle.target_kind(),
            slot: handle.slot(),
            position,
        })?;
        self.tracked_voices
            .get_mut(&voice)
            .expect("validated voice")
            .effect_order = order;
        Ok(())
    }

    pub fn effect_count(&self, voice: AudioVoiceId) -> Result<usize, AudioError> {
        Ok(self
            .effect_voice(voice)
            .ok_or_else(|| invalid("voice", "voice is not active"))?
            .effects
            .iter()
            .flatten()
            .count())
    }

    pub fn effect_kind(&self, handle: AudioEffect) -> Option<AudioEffectKind> {
        self.effect(handle).map(|effect| effect.kind)
    }

    pub fn effect_param(
        &self,
        handle: AudioEffect,
        index: usize,
    ) -> Option<acacia_audio_effects::effects::AudioEffectParameterValue<'_>> {
        self.effect(handle)?
            .values
            .get(index)
            .map(acacia_audio_effects::effects::PreparedAudioEffectParameterValue::borrowed)
    }

    pub fn reset_effect_cost(&self, handle: AudioEffect) -> Result<(), AudioError> {
        let voice = self.validate_effect(handle)?;
        self.tracked_voices[&voice].monitor.effect_meters()[handle.slot()]
            .cost
            .reset();
        Ok(())
    }

    pub fn effect_cost(&self, handle: AudioEffect) -> Option<CpuCost> {
        let voice = self.validate_effect(handle).ok()?;
        Some(
            self.tracked_voices.get(&voice)?.monitor.effect_meters()[handle.slot()]
                .cost
                .read(),
        )
    }

    pub fn effect_latency_frames(&self, handle: AudioEffect) -> Option<usize> {
        let effect = self.effect(handle)?;
        let AudioEffectTargetKind::Voice(voice) = handle.target_kind() else {
            return None;
        };
        let tracked = self.tracked_voices.get(&voice)?;
        Some(
            tracked.monitor.effect_meters()[handle.slot()]
                .latency_frames()
                .unwrap_or(if effect.bypass { 0 } else { effect.latency_frames }),
        )
    }

    pub fn voice_effect_latency_frames(&self, voice: AudioVoiceId) -> Option<usize> {
        let tracked = self.effect_voice(voice)?;
        Some(
            tracked
                .effects
                .iter()
                .enumerate()
                .filter_map(|(slot, effect)| {
                    effect.as_ref().map(|effect| {
                        tracked.monitor.effect_meters()[slot]
                            .latency_frames()
                            .unwrap_or(if effect.bypass { 0 } else { effect.latency_frames })
                    })
                })
                .fold(0usize, usize::saturating_add),
        )
    }

    fn free_effect_slot(&self, voice: AudioVoiceId) -> Result<usize, AudioError> {
        self.effect_voice(voice)
            .ok_or_else(|| invalid("voice", "voice is not active"))?
            .effects
            .iter()
            .position(Option::is_none)
            .ok_or_else(|| invalid("effect", "voice has no free effect slots"))
    }

    pub(super) fn effect_format(&self) -> (RenderLimits, u32) {
        self.render_resources().map_or_else(
            || {
                (
                    RenderLimits::new(
                        self.runtime_config.buffer_size as usize,
                        self.runtime_config.resolved_mix_layout(2).channels(),
                    ),
                    self.runtime_config.sample_rate,
                )
            },
            |resources| (resources.limits, resources.sample_rate),
        )
    }

    pub fn add_effect(&mut self, voice: AudioVoiceId, config: &AudioEffectConfig) -> Result<AudioEffect, AudioError> {
        let slot = self.free_effect_slot(voice)?;
        let (limits, rate) = self.effect_format();
        let effect =
            acacia_audio_mixer::effects::chain::PreparedEffect::from_config(config, limits, rate, &self.memory())?;
        self.install_voice_effect(voice, slot, Some(effect))?;
        #[cfg(feature = "convolution")]
        self.queue_voice_impulse(voice, slot, config);
        let effect = self.tracked_voices[&voice].effects[slot]
            .as_ref()
            .expect("installed effect");
        Ok(AudioEffect::from_parts(
            AudioEffectTargetKind::Voice(voice),
            slot,
            effect.generation,
        ))
    }

    pub fn add_custom_effect(
        &mut self,
        voice: AudioVoiceId,
        build: impl FnOnce(usize, usize, u32) -> Box<dyn AudioEffectProcessor>,
    ) -> Result<AudioEffect, AudioError> {
        self.build_custom_effect(voice, |frames, channels, rate| Ok(build(frames, channels, rate)))
    }

    pub fn add_native_effect(
        &mut self,
        voice: AudioVoiceId,
        factory: &acacia_audio_dsp::processor::NativeEffectFactory,
    ) -> Result<AudioEffect, AudioError> {
        let memory = self.memory();
        self.build_custom_effect(voice, |frames, channels, rate| {
            factory.create(frames, channels, rate, &memory)
        })
    }

    fn build_custom_effect(
        &mut self,
        voice: AudioVoiceId,
        build: impl FnOnce(usize, usize, u32) -> Result<Box<dyn AudioEffectProcessor>, AudioError>,
    ) -> Result<AudioEffect, AudioError> {
        let slot = self.free_effect_slot(voice)?;
        let (limits, rate) = self.effect_format();
        let effect = build(limits.max_frames, limits.out_channels, rate)?;
        acacia_audio_effects::effects::parameter::validate_effect(effect.as_ref())?;
        if effect.kind() != AudioEffectKind::Custom {
            return Err(invalid("effect", "a custom effect must report the Custom kind"));
        }
        self.install_voice_effect(
            voice,
            slot,
            Some(acacia_audio_mixer::effects::chain::PreparedEffect::new(
                effect,
                &self.memory(),
            )?),
        )?;
        let effect = self.tracked_voices[&voice].effects[slot]
            .as_ref()
            .expect("installed effect");
        Ok(AudioEffect::from_parts(
            AudioEffectTargetKind::Voice(voice),
            slot,
            effect.generation,
        ))
    }

    fn install_voice_effect(
        &mut self,
        voice: AudioVoiceId,
        slot: usize,
        effect: Option<acacia_audio_mixer::effects::chain::PreparedEffect>,
    ) -> Result<(), AudioError> {
        debug_assert!(slot < MAX_EFFECTS);
        self.validate_effect_sidechain_key(effect.as_ref().and_then(|effect| effect.effect().sidechain()))?;
        let control = effect
            .as_ref()
            .map(|effect| EffectControl::from_effect(effect.effect(), &self.memory()))
            .transpose()?;
        self.command_sink().send(AudioCommand::SetVoiceEffect {
            voice_id: voice,
            slot,
            effect,
            bypass: false,
        })?;
        let tracked = self.tracked_voices.get_mut(&voice).expect("validated voice");
        tracked.effect_order.install(slot, control.is_some());
        if let Some(previous) = &tracked.effects[slot] {
            acacia_audio_voice::voice::effect_modulation::retire_effect(
                &mut tracked.modulators,
                slot,
                previous.kind,
                |value| value.definition.target(),
            );
        }
        tracked.effects[slot] = control;
        Ok(())
    }

    pub fn remove_effect(&mut self, handle: AudioEffect) -> Result<(), AudioError> {
        let voice = self.validate_effect(handle)?;
        self.install_voice_effect(voice, handle.slot(), None)?;
        #[cfg(feature = "convolution")]
        self.pending_voice_impulses.remove(&(voice.raw(), handle.slot()));
        Ok(())
    }

    pub fn set_effect_param<'a>(
        &mut self,
        handle: AudioEffect,
        index: usize,
        value: impl Into<acacia_audio_effects::effects::AudioEffectParameterValue<'a>>,
    ) -> Result<(), AudioError> {
        let voice = self.validate_effect(handle)?;
        let value = acacia_audio_effects::PreparedAudioEffectParameterValue::new(
            &self.tracked_voices[&voice].effects[handle.slot()]
                .as_ref()
                .expect("validated effect")
                .clamp_value(index, value.into())?,
            &self.memory(),
        )?;
        self.command_sink().send(AudioCommand::SetVoiceEffectParam {
            voice_id: voice,
            slot: handle.slot(),
            index,
            value: value.clone(),
        })?;
        self.tracked_voices.get_mut(&voice).expect("validated voice").effects[handle.slot()]
            .as_mut()
            .expect("validated effect")
            .values[index] = value;
        Ok(())
    }

    pub fn set_effect_sidechain(
        &mut self,
        handle: AudioEffect,
        key: Option<acacia_audio_core::AudioBusId>,
    ) -> Result<(), AudioError> {
        let voice = self.validate_effect(handle)?;
        self.validate_effect_sidechain_key(key)?;
        let effect = self.effect(handle).expect("validated effect");
        if effect.kind != AudioEffectKind::MultibandDynamics {
            return Err(invalid(
                "effect sidechain",
                "external detector requires multiband dynamics",
            ));
        }
        let (limits, _) = self.effect_format();
        self.command_sink().send(AudioCommand::SetEffectSidechain {
            target: handle.target_kind(),
            slot: handle.slot(),
            key,
        })?;
        let effect = self.tracked_voices.get_mut(&voice).expect("validated voice").effects[handle.slot()]
            .as_mut()
            .expect("validated effect");
        effect.update_sidechain(key, limits.max_frames);
        Ok(())
    }

    pub(super) fn validate_effect_sidechain_key(
        &self,
        key: Option<acacia_audio_core::AudioBusId>,
    ) -> Result<(), AudioError> {
        if let Some(key) = key {
            acacia_audio_mixer::mixer::topology::GraphLayout::with_config(&self.runtime_config, |layout| {
                if layout.index(key).is_none() {
                    return Err(AudioError::InvalidBus(key.raw().to_string()));
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    pub fn set_effect_bypass(&mut self, handle: AudioEffect, bypass: bool) -> Result<(), AudioError> {
        let voice = self.validate_effect(handle)?;
        self.command_sink().send(AudioCommand::SetVoiceEffectBypass {
            voice_id: voice,
            slot: handle.slot(),
            bypass,
        })?;
        self.tracked_voices.get_mut(&voice).expect("validated voice").effects[handle.slot()]
            .as_mut()
            .expect("validated effect")
            .bypass = bypass;
        Ok(())
    }

    #[cfg(not(feature = "convolution"))]
    pub fn set_impulse_response(
        &mut self,
        _handle: AudioEffect,
        _clip: &acacia_audio_core::AudioClip,
    ) -> Result<(), AudioError> {
        Err(AudioError::UnsupportedFormat("convolution support is disabled".into()))
    }
}
fn invalid(name: &'static str, reason: &'static str) -> AudioError {
    AudioError::InvalidParameter { name, reason }
}

#[cfg(feature = "convolution")]
#[cfg(feature = "test-support")]
pub mod impulse;

#[cfg(feature = "convolution")]
#[cfg(not(feature = "test-support"))]
mod impulse;

#[cfg(test)]
#[path = "../tests/voice_effects.rs"]
pub(crate) mod tests;
