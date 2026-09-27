use super::*;

impl MixerEngine {
    pub(super) fn apply_voice_modulation_command(&mut self, command: AudioCommand) {
        match command {
            AudioCommand::SetVoiceTapeSpeed {
                voice_id,
                speed,
                ramp,
            } => {
                let rate = self.output_sample_rate;
                if let Some(voice) = self.voice_mut(&voice_id)
                    && matches!(
                        voice.sample_source,
                        VoiceSampleSource::Buffer(_) | VoiceSampleSource::Stream(_)
                    )
                {
                    voice.tape = FadeState::new_transition(
                        voice.tape.current,
                        speed,
                        ramp.duration_samples(rate),
                        ramp.shape,
                    );
                }
            }
            AudioCommand::SetVoiceDucking {
                voice_id,
                gain,
                fade,
                dsp_sample,
            } => {
                let rate = self.output_sample_rate;
                let now = self.clock.current_samples();
                if let Some(voice) = self.voice_mut(&voice_id) {
                    let at = now.max(voice.ducking_sample);
                    voice.advance_ducking(at);
                    let late = at.saturating_sub(dsp_sample).min(u64::from(u32::MAX)) as u32;
                    voice.ducking_fade = FadeState::new_transition(
                        voice.ducking_fade.current,
                        sanitize_volume(gain).min(1.0),
                        fade.duration_samples(rate).saturating_sub(late),
                        fade.shape,
                    );
                }
            }
            AudioCommand::SetVoiceModulator {
                voice_id,
                slot,
                modulator,
            } => {
                if slot < crate::MAX_MODULATORS
                    && modulator.is_none_or(|m| m.validate().is_ok())
                    && let Some(voice) = self.voice_mut(&voice_id)
                {
                    voice.modulators[slot] =
                        modulator.map(crate::voice::modulation::ModulatorState::new);
                    voice
                        .effect_modulation
                        .sync(&mut voice.effects, &voice.modulators);
                    if voice.key_off {
                        voice.key_off();
                    }
                }
            }
            _ => unreachable!("voice modulation command"),
        }
    }
}
