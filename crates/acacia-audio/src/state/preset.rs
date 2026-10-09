use super::{AudioState, TrackedVoice};

#[cfg(feature = "convolution")]
pub(super) mod loading;
use crate::dsp::chain::{EffectChain, MAX_EFFECTS};
use crate::mixer::control::EffectControl;
use crate::voice::routing::{MAX_VOICE_SENDS, update_send};
use crate::{AudioCommand, AudioError, VoiceId, VoicePreset, VoiceSend};

pub(super) struct PreparedPreset {
    pub modulators: [Option<crate::Modulator>; crate::MAX_MODULATORS],
    pub chain: EffectChain,
    pub controls: [Option<EffectControl>; MAX_EFFECTS],
    pub sends: [Option<VoiceSend>; MAX_VOICE_SENDS],
}

impl AudioState {
    pub(super) fn prepare_voice_preset(
        &self,
        preset: &VoicePreset,
    ) -> Result<PreparedPreset, AudioError> {
        if preset.effects.len() > MAX_EFFECTS
            || preset.sends.len() > MAX_VOICE_SENDS
            || preset.modulators.len() > crate::MAX_MODULATORS
        {
            return Err(AudioError::InvalidParameter {
                name: "voice preset",
                reason: "at most eight effects, eight sends and eight modulators are supported",
            });
        }
        let mut prepared = PreparedPreset {
            modulators: [None; crate::MAX_MODULATORS],
            chain: EffectChain::default(),
            controls: std::array::from_fn(|_| None),
            sends: [None; MAX_VOICE_SENDS],
        };
        for (slot, modulator) in preset.modulators.iter().enumerate() {
            if let Some(modulator) = modulator {
                modulator.validate()?;
                modulator.validate_custom_target(|_| None)?;
            }
            prepared.modulators[slot] = *modulator;
        }
        if !preset.sends.is_empty() {
            crate::mixer::topology::GraphLayout::with_config(&self.runtime_config, |layout| {
                for send in &preset.sends {
                    if layout.index(send.bus).is_none() {
                        return Err(AudioError::InvalidBus(send.bus.0.to_string()));
                    }
                    update_send(&mut prepared.sends, *send)?;
                }
                Ok(())
            })?;
        }
        let (limits, rate) = self.effect_format();
        for (slot, preset) in preset.effects.iter().enumerate() {
            let values = preset.parameter_values()?;
            let mut effect = crate::dsp::chain::PreparedEffect::from_config(
                &preset.effect,
                limits,
                rate,
                &self.memory(),
            )?;
            for (index, value) in values.into_iter().enumerate() {
                effect.set_param(index, value.into());
            }
            let mut control = EffectControl::from_effect(effect.effect(), &self.memory())?;
            control.bypass = preset.bypass;
            prepared.controls[slot] = Some(control);
            prepared.chain.install(slot, Some(effect));
            prepared.chain.bypass[slot] = preset.bypass;
        }
        Ok(prepared)
    }

    pub fn apply_preset(&mut self, voice: VoiceId, preset: &VoicePreset) -> Result<(), AudioError> {
        if self
            .tracked_voices
            .get(&voice)
            .is_none_or(|voice| voice.monitor.read().state.is_terminal())
        {
            return Err(AudioError::InvalidParameter {
                name: "voice",
                reason: "voice is not active",
            });
        }
        let prepared = self.prepare_voice_preset(preset)?;
        let time_stretch = if prepared.modulators.iter().flatten().any(|m| m.transposes()) {
            self.prepare_transposition(voice)?
        } else {
            None
        };
        let mut application = PresetApplication {
            prepared,
            time_stretch,
        };
        #[cfg(feature = "convolution")]
        if preset.effects.iter().any(|effect| {
            matches!(
                effect.effect,
                crate::DspEffectConfig::ConvolutionReverb { .. }
            )
        }) {
            let load = loading::PresetLoad::new(
                application,
                preset,
                &self.tracked_voices[&voice],
                self.banks(),
                &self.memory(),
            )?;
            self.tracked_voices
                .get_mut(&voice)
                .expect("validated voice")
                .preset_load = load;
            return Ok(());
        }
        let sender = self.command_sink();
        let tracked = self
            .tracked_voices
            .get_mut(&voice)
            .expect("validated voice");
        application.submit(voice, tracked, &sender)?;
        #[cfg(feature = "convolution")]
        {
            tracked.preset_load = Default::default();
            self.pending_voice_impulses
                .retain(|(id, _), _| *id != voice.0);
        }
        Ok(())
    }

    #[cfg(not(feature = "convolution"))]
    pub fn preset_load_state(
        &self,
        voice: VoiceId,
    ) -> Option<&crate::mixer::control::EffectLoadState> {
        self.tracked_voices
            .get(&voice)
            .map(|_| &crate::mixer::control::EffectLoadState::Ready)
    }

    pub(super) fn queue_preset_impulses(&mut self, voice: VoiceId, preset: &VoicePreset) {
        #[cfg(feature = "convolution")]
        {
            self.pending_voice_impulses
                .retain(|(id, _), _| *id != voice.0);
            for (slot, effect) in preset.effects.iter().enumerate() {
                self.queue_voice_impulse(voice, slot, &effect.effect);
            }
        }
        #[cfg(not(feature = "convolution"))]
        let _ = (voice, preset);
    }
}

struct PresetApplication {
    prepared: PreparedPreset,
    time_stretch: Option<Box<crate::voice::time_stretch::PreparedTimeStretch>>,
}

impl PresetApplication {
    fn submit(
        &mut self,
        voice: VoiceId,
        tracked: &mut TrackedVoice,
        sender: &crate::state::command_sink::CommandSink,
    ) -> Result<(), AudioError> {
        let prepared_now = self.time_stretch.is_some();
        let prepared = &mut self.prepared;
        let order = prepared.chain.order;
        let command = AudioCommand::SetVoicePreset {
            time_stretch: self.time_stretch.take(),
            modulators: prepared.modulators,
            voice_id: voice,
            effects: std::mem::take(&mut prepared.chain),
            sends: prepared.sends,
        };
        if let Err(command) = sender.try_send(command) {
            let AudioCommand::SetVoicePreset {
                effects,
                time_stretch,
                ..
            } = command
            else {
                unreachable!("refused command preserves its payload")
            };
            prepared.chain = effects;
            self.time_stretch = time_stretch;
            return Err(AudioError::CommandQueueFull);
        }
        tracked.effect_order = order;
        tracked.effects = std::mem::take(&mut prepared.controls);
        tracked.time_stretch_prepared |= prepared_now;
        tracked.modulators = prepared
            .modulators
            .map(|value| value.map(crate::voice::modulation::control::ModulatorSlot::new));
        let automation = crate::voice::routing::remap_send_values(
            &tracked.sends,
            &prepared.sends,
            &mut tracked.automation[2..],
        );
        for (track, next) in tracked.automation[2..].iter_mut().zip(automation) {
            *track = next;
        }
        tracked.sends = prepared.sends;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/voice_preset.rs"]
mod tests;
