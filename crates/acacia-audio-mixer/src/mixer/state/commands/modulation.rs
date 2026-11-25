use super::*;
use acacia_audio_clock::FadeInternal;
use acacia_audio_voice::voice::modulation::ModulatorInternal;

impl MixerEngine {
    pub(super) fn apply_modulation_command(&mut self, command: AudioCommand) {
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
                initial_control,
                mut prepared,
            } => {
                if slot < acacia_audio_voice::voice::modulation::MAX_MODULATORS
                    && modulator.is_none_or(|m| m.validate().is_ok())
                    && let Some(voice) = self.voice_mut(&voice_id)
                {
                    voice.install_time_stretch(&mut prepared);
                    voice.modulators[slot] =
                        modulator.map(acacia_audio_voice::voice::modulation::ModulatorState::new);
                    voice.effects.sync_modulation(&voice.modulators);
                    if let Some(modulator) = &mut voice.modulators[slot] {
                        if voice.key_off {
                            modulator.key_off();
                        }
                        if let Some(action) = initial_control {
                            modulator.control(action);
                        }
                    }
                }
                if let Some(retired) = prepared {
                    self.reclaimer.defer(Reclaim::TimeStretch(retired));
                }
            }
            AudioCommand::ControlVoiceModulator {
                voice_id,
                slot,
                action,
            } => {
                if let Some(modulator) = self
                    .voice_mut(&voice_id)
                    .and_then(|voice| voice.modulators.get_mut(slot))
                    .and_then(Option::as_mut)
                {
                    modulator.control(action);
                }
            }
            AudioCommand::SetBusModulator {
                bus,
                slot,
                modulator,
            } => {
                if slot < acacia_audio_voice::voice::modulation::MAX_MODULATORS
                    && modulator.is_none_or(|m| m.validate_bus().is_ok())
                    && let Some(bus) = self.graph.find_bus_mut(bus)
                {
                    bus.modulators[slot] =
                        modulator.map(acacia_audio_voice::voice::modulation::ModulatorState::new);
                    bus.effects.sync_modulation(&bus.modulators);
                }
            }
            AudioCommand::ControlBusModulator { bus, slot, action } => {
                if let Some(modulator) = self
                    .graph
                    .find_bus_mut(bus)
                    .and_then(|bus| bus.modulators.get_mut(slot))
                    .and_then(Option::as_mut)
                {
                    modulator.control(action);
                }
            }
            _ => unreachable!("modulation command"),
        }
    }
}
