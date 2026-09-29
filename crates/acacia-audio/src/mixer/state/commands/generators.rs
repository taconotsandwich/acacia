use super::*;

impl MixerEngine {
    pub(super) fn apply_generator_command(&mut self, command: AudioCommand) {
        match command {
            AudioCommand::ReplaceSourceGraph {
                voice_id,
                mut replacement,
            } => {
                let result = match self.voice_mut(&voice_id) {
                    Some(voice) => {
                        if voice.key_off {
                            replacement.renderer.begin_tail();
                        }
                        match &mut voice.sample_source {
                            VoiceSampleSource::Graph(graph) => graph.replace(replacement),
                            _ => Err(replacement),
                        }
                    }
                    None => Err(replacement),
                };
                if let Err(replacement) = result {
                    replacement.reject();
                    self.reclaimer.defer(Reclaim::SourceGraph(replacement));
                }
            }
            AudioCommand::PlaySourceGraph {
                voice_id,
                mut graph,
                start,
            } => {
                if start.key_off {
                    graph.begin_tail();
                }
                let channels = graph.channels() as u16;
                let voice = self.new_active_voice(
                    voice_id,
                    VoiceSampleSource::Graph(graph),
                    self.output_sample_rate,
                    channels,
                    start,
                );
                self.start_voice(voice);
            }
            AudioCommand::PlayOscillator {
                voice_id,
                oscillator,
                start,
            } => {
                let voice = self.new_active_voice(
                    voice_id,
                    VoiceSampleSource::Oscillator(crate::voice::oscillator::Oscillator::new(
                        oscillator,
                    )),
                    self.output_sample_rate,
                    1,
                    start,
                );
                self.start_voice(voice);
            }
            AudioCommand::SetOscillator {
                voice_id,
                oscillator,
            } => {
                if let Some(voice) = self.voice_mut(&voice_id)
                    && let VoiceSampleSource::Oscillator(source) = &mut voice.sample_source
                {
                    source.set_options(oscillator);
                }
            }
            AudioCommand::ResetOscillatorPhase { voice_id, phase } => {
                if let Some(voice) = self.voice_mut(&voice_id)
                    && let VoiceSampleSource::Oscillator(source) = &mut voice.sample_source
                {
                    source.reset_phase(phase);
                }
            }
            AudioCommand::PlayGranular {
                voice_id,
                mut granular,
                start,
            } => {
                if start.key_off {
                    granular.key_off();
                }
                let voice = self.new_active_voice(
                    voice_id,
                    VoiceSampleSource::Granular(granular),
                    self.output_sample_rate,
                    1,
                    start,
                );
                self.start_voice(voice);
            }
            AudioCommand::SetGranular { voice_id, options } => {
                if let Some(voice) = self.voice_mut(&voice_id)
                    && let VoiceSampleSource::Granular(source) = &mut voice.sample_source
                {
                    source.set_options(options);
                }
            }
            AudioCommand::SeekGranular {
                voice_id,
                seconds,
                interpolation_seconds,
            } => {
                let rate = self.output_sample_rate;
                if let Some(voice) = self.voice_mut(&voice_id)
                    && let VoiceSampleSource::Granular(source) = &mut voice.sample_source
                    && seconds <= source.duration()
                {
                    source.seek(seconds, interpolation_seconds, rate);
                }
            }
            _ => unreachable!("generator command"),
        }
    }
}
