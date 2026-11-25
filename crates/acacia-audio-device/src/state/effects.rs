use super::{AudioState, TrackedVoice};
use acacia_audio_clock::EffectHandle;
use acacia_audio_clock::EffectTarget;
use acacia_audio_core::RenderLimits;
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_effects::MAX_EFFECTS;
use acacia_audio_effects::cost::CpuCost;
use acacia_audio_effects::dsp::DspEffect;
use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_effects::dsp::DspEffectKind;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioConfigInternal;
use acacia_audio_mixer::dsp::chain::preparation::PreparedEffectInternal;
use acacia_audio_mixer::mixer::topology::config::GraphLayoutInternal;
use acacia_audio_mixer_control::control::EffectControl;
use acacia_audio_mixer_control::control::effect_control::EffectControlInternal as _;
use acacia_audio_voice::voice::monitor::VoiceMonitorInternal;

impl AudioState {
    fn effect_voice(&self, voice: VoiceId) -> Option<&TrackedVoice> {
        self.tracked_voices
            .get(&voice)
            .filter(|voice| !voice.monitor.read().state.is_terminal())
    }

    pub fn effect_handle(&self, voice: VoiceId, slot: usize) -> Option<EffectHandle> {
        let effect = self.effect_voice(voice)?.effects.get(slot)?.as_ref()?;
        Some(EffectHandle {
            target: EffectTarget::Voice(voice),
            slot,
            generation: effect.generation,
        })
    }

    pub fn effect(&self, handle: EffectHandle) -> Option<&EffectControl> {
        let EffectTarget::Voice(voice) = handle.target else {
            return None;
        };
        let effect = self
            .effect_voice(voice)?
            .effects
            .get(handle.slot)?
            .as_ref()?;
        (effect.generation == handle.generation).then_some(effect)
    }

    fn validate_effect(&self, handle: EffectHandle) -> Result<VoiceId, AudioError> {
        self.effect(handle).ok_or_else(|| {
            invalid(
                "effect",
                "effect handle is stale or belongs to another target",
            )
        })?;
        let EffectTarget::Voice(voice) = handle.target else {
            unreachable!()
        };
        Ok(voice)
    }

    /// Zero-based processing position, independent of the handle's storage slot.
    pub fn effect_position(&self, handle: EffectHandle) -> Option<usize> {
        let voice = self.validate_effect(handle).ok()?;
        self.effect_voice(voice)?.effect_order.position(handle.slot)
    }

    /// Move to a zero-based position within the occupied chain. The handle,
    /// processor history, bypass, parameter bindings and meters are preserved.
    pub fn move_effect(&mut self, handle: EffectHandle, position: usize) -> Result<(), AudioError> {
        let voice = self.validate_effect(handle)?;
        let mut order = self.tracked_voices[&voice].effect_order;
        order.move_to(handle.slot, position)?;
        self.command_sink().send(AudioCommand::MoveEffect {
            target: handle.target,
            slot: handle.slot,
            position,
        })?;
        self.tracked_voices
            .get_mut(&voice)
            .expect("validated voice")
            .effect_order = order;
        Ok(())
    }

    pub fn effect_count(&self, voice: VoiceId) -> Result<usize, AudioError> {
        Ok(self
            .effect_voice(voice)
            .ok_or_else(|| invalid("voice", "voice is not active"))?
            .effects
            .iter()
            .flatten()
            .count())
    }

    pub fn effect_kind(&self, handle: EffectHandle) -> Option<DspEffectKind> {
        self.effect(handle).map(|effect| effect.kind)
    }

    pub fn effect_param(
        &self,
        handle: EffectHandle,
        index: usize,
    ) -> Option<acacia_audio_effects::dsp::DspValue<'_>> {
        self.effect(handle)?
            .values
            .get(index)
            .map(acacia_audio_effects::dsp::PreparedDspValue::borrowed)
    }

    pub fn reset_effect_cost(&self, handle: EffectHandle) -> Result<(), AudioError> {
        let voice = self.validate_effect(handle)?;
        self.tracked_voices[&voice].monitor.effect_meters()[handle.slot]
            .cost
            .reset();
        Ok(())
    }

    pub fn effect_cost(&self, handle: EffectHandle) -> Option<CpuCost> {
        let voice = self.validate_effect(handle).ok()?;
        Some(
            self.tracked_voices.get(&voice)?.monitor.effect_meters()[handle.slot]
                .cost
                .read(),
        )
    }

    pub fn effect_latency_frames(&self, handle: EffectHandle) -> Option<usize> {
        let effect = self.effect(handle)?;
        let EffectTarget::Voice(voice) = handle.target else {
            return None;
        };
        let tracked = self.tracked_voices.get(&voice)?;
        Some(
            tracked.monitor.effect_meters()[handle.slot]
                .latency_frames()
                .unwrap_or(if effect.bypass {
                    0
                } else {
                    effect.latency_frames
                }),
        )
    }

    pub fn voice_effect_latency_frames(&self, voice: VoiceId) -> Option<usize> {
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
                            .unwrap_or(if effect.bypass {
                                0
                            } else {
                                effect.latency_frames
                            })
                    })
                })
                .fold(0usize, usize::saturating_add),
        )
    }

    fn free_effect_slot(&self, voice: VoiceId) -> Result<usize, AudioError> {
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

    pub fn add_effect(
        &mut self,
        voice: VoiceId,
        config: &DspEffectConfig,
    ) -> Result<EffectHandle, AudioError> {
        let slot = self.free_effect_slot(voice)?;
        let (limits, rate) = self.effect_format();
        let effect = acacia_audio_mixer::dsp::chain::PreparedEffect::from_config(
            config,
            limits,
            rate,
            &self.memory(),
        )?;
        self.install_voice_effect(voice, slot, Some(effect))?;
        #[cfg(feature = "convolution")]
        self.queue_voice_impulse(voice, slot, config);
        let effect = self.tracked_voices[&voice].effects[slot]
            .as_ref()
            .expect("installed effect");
        Ok(EffectHandle {
            target: EffectTarget::Voice(voice),
            slot,
            generation: effect.generation,
        })
    }

    pub fn add_custom_effect(
        &mut self,
        voice: VoiceId,
        build: impl FnOnce(usize, usize, u32) -> Box<dyn DspEffect>,
    ) -> Result<EffectHandle, AudioError> {
        self.build_custom_effect(voice, |frames, channels, rate| {
            Ok(build(frames, channels, rate))
        })
    }

    pub fn add_native_effect(
        &mut self,
        voice: VoiceId,
        factory: &acacia_audio_dsp::processor::NativeDspFactory,
    ) -> Result<EffectHandle, AudioError> {
        let memory = self.memory();
        self.build_custom_effect(voice, |frames, channels, rate| {
            factory.create(frames, channels, rate, &memory)
        })
    }

    fn build_custom_effect(
        &mut self,
        voice: VoiceId,
        build: impl FnOnce(usize, usize, u32) -> Result<Box<dyn DspEffect>, AudioError>,
    ) -> Result<EffectHandle, AudioError> {
        let slot = self.free_effect_slot(voice)?;
        let (limits, rate) = self.effect_format();
        let effect = build(limits.max_frames, limits.out_channels, rate)?;
        acacia_audio_effects::dsp::parameter::validate_effect(effect.as_ref())?;
        if effect.kind() != DspEffectKind::Custom {
            return Err(invalid(
                "effect",
                "a custom effect must report the Custom kind",
            ));
        }
        self.install_voice_effect(
            voice,
            slot,
            Some(acacia_audio_mixer::dsp::chain::PreparedEffect::new(
                effect,
                &self.memory(),
            )?),
        )?;
        let effect = self.tracked_voices[&voice].effects[slot]
            .as_ref()
            .expect("installed effect");
        Ok(EffectHandle {
            target: EffectTarget::Voice(voice),
            slot,
            generation: effect.generation,
        })
    }

    fn install_voice_effect(
        &mut self,
        voice: VoiceId,
        slot: usize,
        effect: Option<acacia_audio_mixer::dsp::chain::PreparedEffect>,
    ) -> Result<(), AudioError> {
        debug_assert!(slot < MAX_EFFECTS);
        self.validate_effect_sidechain_key(
            effect
                .as_ref()
                .and_then(|effect| effect.effect().sidechain()),
        )?;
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
        let tracked = self
            .tracked_voices
            .get_mut(&voice)
            .expect("validated voice");
        tracked.effect_order.install(slot, control.is_some());
        if let Some(previous) = &tracked.effects[slot] {
            acacia_audio_voice::voice::effect_modulation::retire_effect(
                &mut tracked.modulators,
                slot,
                previous.kind,
                |value| value.definition.target,
            );
        }
        tracked.effects[slot] = control;
        Ok(())
    }

    pub fn remove_effect(&mut self, handle: EffectHandle) -> Result<(), AudioError> {
        let voice = self.validate_effect(handle)?;
        self.install_voice_effect(voice, handle.slot, None)?;
        #[cfg(feature = "convolution")]
        self.pending_voice_impulses.remove(&(voice.0, handle.slot));
        Ok(())
    }

    pub fn set_effect_param<'a>(
        &mut self,
        handle: EffectHandle,
        index: usize,
        value: impl Into<acacia_audio_effects::dsp::DspValue<'a>>,
    ) -> Result<(), AudioError> {
        let voice = self.validate_effect(handle)?;
        let value = self.tracked_voices[&voice].effects[handle.slot]
            .as_ref()
            .expect("validated effect")
            .clamp_value(index, value.into())?
            .prepare(&self.memory())?;
        self.command_sink()
            .send(AudioCommand::SetVoiceEffectParam {
                voice_id: voice,
                slot: handle.slot,
                index,
                value: value.clone(),
            })?;
        self.tracked_voices
            .get_mut(&voice)
            .expect("validated voice")
            .effects[handle.slot]
            .as_mut()
            .expect("validated effect")
            .values[index] = value;
        Ok(())
    }

    pub fn set_effect_sidechain(
        &mut self,
        handle: EffectHandle,
        key: Option<acacia_audio_core::BusId>,
    ) -> Result<(), AudioError> {
        let voice = self.validate_effect(handle)?;
        self.validate_effect_sidechain_key(key)?;
        let effect = self.effect(handle).expect("validated effect");
        if effect.kind != DspEffectKind::MultibandDynamics {
            return Err(invalid(
                "effect sidechain",
                "external detector requires multiband dynamics",
            ));
        }
        let (limits, _) = self.effect_format();
        self.command_sink().send(AudioCommand::SetEffectSidechain {
            target: handle.target,
            slot: handle.slot,
            key,
        })?;
        let effect = self
            .tracked_voices
            .get_mut(&voice)
            .expect("validated voice")
            .effects[handle.slot]
            .as_mut()
            .expect("validated effect");
        effect.update_sidechain(key, limits.max_frames);
        Ok(())
    }

    pub(super) fn validate_effect_sidechain_key(
        &self,
        key: Option<acacia_audio_core::BusId>,
    ) -> Result<(), AudioError> {
        if let Some(key) = key {
            acacia_audio_mixer::mixer::topology::GraphLayout::with_config(
                &self.runtime_config,
                |layout| {
                    if layout.index(key).is_none() {
                        return Err(AudioError::InvalidBus(key.0.to_string()));
                    }
                    Ok(())
                },
            )?;
        }
        Ok(())
    }

    pub fn set_effect_bypass(
        &mut self,
        handle: EffectHandle,
        bypass: bool,
    ) -> Result<(), AudioError> {
        let voice = self.validate_effect(handle)?;
        self.command_sink()
            .send(AudioCommand::SetVoiceEffectBypass {
                voice_id: voice,
                slot: handle.slot,
                bypass,
            })?;
        self.tracked_voices
            .get_mut(&voice)
            .expect("validated voice")
            .effects[handle.slot]
            .as_mut()
            .expect("validated effect")
            .bypass = bypass;
        Ok(())
    }

    #[cfg(not(feature = "convolution"))]
    pub fn set_impulse_response(
        &mut self,
        _handle: EffectHandle,
        _clip: &acacia_audio_core::AudioClip,
    ) -> Result<(), AudioError> {
        Err(AudioError::UnsupportedFormat(
            "convolution support is disabled".into(),
        ))
    }
}
test_access! {

fn invalid(name: &'static str, reason: &'static str) -> AudioError {
    AudioError::InvalidParameter { name, reason }
}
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
