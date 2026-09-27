use super::AudioState;
use crate::dsp::chain::{EffectChain, MAX_EFFECTS};
use crate::mixer::control::EffectControl;
use crate::voice::routing::{MAX_VOICE_SENDS, update_send};
use crate::{AudioCommand, AudioError, VoiceId, VoicePreset, VoiceSend};

pub(super) struct PreparedPreset {
    pub volume_modulators: [Option<crate::VolumeModulator>; crate::MAX_VOLUME_MODULATORS],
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
            || preset.volume_modulators.len() > crate::MAX_VOLUME_MODULATORS
        {
            return Err(AudioError::InvalidParameter {
                name: "voice preset",
                reason: "at most eight effects, eight sends and eight volume modulators are supported",
            });
        }
        let mut prepared = PreparedPreset {
            volume_modulators: [None; crate::MAX_VOLUME_MODULATORS],
            chain: EffectChain::default(),
            controls: std::array::from_fn(|_| None),
            sends: [None; MAX_VOICE_SENDS],
        };
        for (slot, modulator) in preset.volume_modulators.iter().enumerate() {
            if let Some(modulator) = modulator {
                modulator.validate()?;
            }
            prepared.volume_modulators[slot] = *modulator;
        }
        let layout = (!preset.sends.is_empty())
            .then(|| crate::mixer::topology::GraphLayout::from_config(&self.runtime_config))
            .transpose()?;
        for send in &preset.sends {
            if layout
                .as_ref()
                .expect("send layout")
                .index(send.bus)
                .is_none()
            {
                return Err(AudioError::InvalidBus(send.bus.0.to_string()));
            }
            update_send(&mut prepared.sends, *send)?;
        }
        let (limits, rate) = self.effect_format();
        for (slot, preset) in preset.effects.iter().enumerate() {
            if preset.parameters.len() > 64 {
                return Err(AudioError::InvalidParameter {
                    name: "preset parameters",
                    reason: "at most 64 parameter edits are supported",
                });
            }
            let mut effect = preset
                .effect
                .build(limits.max_frames, limits.out_channels, rate);
            for &(index, value) in &preset.parameters {
                if !value.is_finite() || !effect.set_param(index, value) {
                    return Err(AudioError::InvalidParameter {
                        name: "preset parameter",
                        reason: "unknown parameter or non-finite value",
                    });
                }
            }
            let mut control = EffectControl::from_effect(effect.as_ref());
            control.bypass = preset.bypass;
            prepared.controls[slot] = Some(control);
            prepared.chain.slots[slot] = Some(effect);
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
        self.command_sink().send(AudioCommand::SetVoicePreset {
            volume_modulators: prepared.volume_modulators,
            voice_id: voice,
            effects: prepared.chain,
            sends: prepared.sends,
        })?;
        let tracked = self
            .tracked_voices
            .get_mut(&voice)
            .expect("validated voice");
        tracked.effects = prepared.controls;
        tracked.volume_modulators = prepared.volume_modulators;
        tracked.sends = prepared.sends;
        self.queue_preset_impulses(voice, preset);
        Ok(())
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

#[cfg(test)]
#[path = "../tests/voice_preset.rs"]
mod tests;
