use super::{AudioState, TrackedVoice};
use acacia_audio_mixer::dsp::chain::EffectChainInternal;
use acacia_audio_mixer::mixer::topology::config::GraphLayoutInternal;
use acacia_audio_mixer::preset::effect::EffectPresetInternal;
use acacia_audio_voice::voice::modulation::ModulatorInternal;

#[cfg(feature = "convolution")]
#[cfg(feature = "test-support")]
pub mod loading;

#[cfg(feature = "convolution")]
#[cfg(not(feature = "test-support"))]
pub(super) mod loading;
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer_control::preset::PreparedPreset;
#[cfg(feature = "convolution")]
use acacia_audio_mixer_control::preset::needs_assets;
use acacia_audio_voice::voice::preset::AudioPreset;

impl AudioState {
    pub(super) fn prepare_voice_preset(
        &self,
        preset: &AudioPreset,
        parameters: Option<&[acacia_audio_source_graph::PresetParameters]>,
    ) -> Result<PreparedPreset, AudioError> {
        let (limits, rate) = self.effect_format();
        PreparedPreset::new(
            preset,
            |slot, effect| {
                let effect = match parameters {
                    Some(parameters) => {
                        effect.prepare_resolved(&parameters[slot], limits, rate, &self.memory())
                    }
                    None => effect.prepare(self.processors()?, limits, rate, &self.memory()),
                }?;
                self.validate_effect_sidechain_key(effect.effect().sidechain())?;
                Ok(effect)
            },
            &self.memory(),
            |modulator| modulator.validate(),
            |sends| {
                if sends.is_empty() {
                    return Ok(());
                }
                acacia_audio_mixer::mixer::topology::GraphLayout::with_config(
                    &self.runtime_config,
                    |layout| {
                        for send in sends {
                            if layout.index(send.bus).is_none() {
                                return Err(AudioError::InvalidBus(send.bus.0.to_string()));
                            }
                        }
                        Ok(())
                    },
                )
            },
        )
    }

    pub fn apply_preset(&mut self, voice: VoiceId, preset: &AudioPreset) -> Result<(), AudioError> {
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
        let prepared = self.prepare_voice_preset(preset, None)?;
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
        if needs_assets(preset) {
            let load = loading::PresetLoad::new(
                application,
                preset,
                &self.tracked_voices[&voice],
                self.tracked_voices[&voice].preset_load.initial,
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
    ) -> Option<&acacia_audio_mixer_control::control::EffectLoadState> {
        self.tracked_voices
            .get(&voice)
            .map(|_| &acacia_audio_mixer_control::control::EffectLoadState::Ready)
    }
}
test_access! {

pub(in crate::state) struct PresetApplication {
    pub(in crate::state) prepared: PreparedPreset,
    pub(in crate::state) time_stretch: Option<Box<acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>>,
}
}

impl PresetApplication {
    fn submit(
        &mut self,
        voice: VoiceId,
        tracked: &mut TrackedVoice,
        sender: &acacia_audio_mixer::state::command_sink::CommandSink,
    ) -> Result<(), AudioError> {
        let prepared_now = self.time_stretch.is_some();
        let prepared = &mut self.prepared;
        let order = prepared.chain.order();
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
        tracked.modulators = prepared.modulators.map(|value| {
            value.map(acacia_audio_voice::voice::modulation::control::ModulatorSlot::new)
        });
        let automation = acacia_audio_voice::voice::routing::remap_send_values(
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
pub(crate) mod tests;
