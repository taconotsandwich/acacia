use super::AudioState;
use acacia_audio_core::{AudioClip, AudioClipData, AudioError, VoiceId};
use acacia_audio_mixer::sampler::options::MidiSamplerOptionsInternal;
use acacia_audio_mixer::voice::oscillator::OscillatorInternal;
use acacia_audio_mixer::{
    command::AudioCommand, state::options::PlayOptions, voice::oscillator::OscillatorOptions,
};
test_access! {

#[derive(Clone, Copy)]
pub(crate) enum StartSource<'a> {
    Clip(&'a AudioClip),
    Midi(
        &'a acacia_audio_mixer::midi::bank::MidiSampleBank,
        Option<&'a acacia_audio_mixer::midi::file::MidiFileTimeline>,
        acacia_audio_mixer::midi::sampler::MidiSamplerOptions,
    ),
    Graph(&'a acacia_audio_mixer::source_graph::SourceGraph),
    Oscillator(OscillatorOptions),
    Granular(&'a AudioClip, acacia_audio_mixer::voice::granular::GranularOptions),
}
}

impl<'a> StartSource<'a> {
    pub(super) fn mix_channels(self) -> u16 {
        match self {
            Self::Clip(clip) => clip.channels,
            Self::Granular(..) | Self::Midi(..) => 2,
            Self::Oscillator(_) => 1,
            Self::Graph(graph) => graph
                .layout()
                .outputs
                .iter()
                .find_map(|pin| match (&*pin.name, pin.signal) {
                    (
                        "audio",
                        acacia_audio_mixer::source_graph::GraphSignal::Audio { channels },
                    ) => Some(channels),
                    _ => None,
                })
                .expect("prepared graph has an audio output"),
        }
    }
    test_access! {
        pub(super) fn validate(
            self,
            output_rate: u32,
            options: &PlayOptions,
        ) -> Result<(), AudioError> {
            match self {
                Self::Clip(clip) => acacia_audio_mixer::state::validate_clip(clip, output_rate),
                Self::Midi(_, timeline, sampler) => {
                    sampler.validate_timeline(timeline, output_rate)?;
                    if options.start_seconds != 0.0 || options.looping || options.loop_region.is_some()
                    {
                        return Err(AudioError::InvalidParameter {
                            name: "MIDI sampler",
                            reason: "use MIDI timeline controls for seek and looping",
                        });
                    }
                    Ok(())
                }
                Self::Graph(graph) => {
                    if graph.sample_rate() != output_rate
                        || options.start_seconds != 0.0
                        || options.looping
                        || options.loop_region.is_some()
                    {
                        return Err(AudioError::InvalidParameter {
                            name: "graph",
                            reason: "requires its prepared sample rate and does not support clip seek or looping options",
                        });
                    }
                    Ok(())
                }
                Self::Granular(clip, granular) => {
                    acacia_audio_mixer::voice::granular::validate_clip(clip)?;
                    granular.validate()?;
                    if options.start_seconds != 0.0 || options.looping || options.loop_region.is_some()
                    {
                        return Err(acacia_audio_mixer::voice::granular::invalid(
                            "granular",
                            "use granular looping and seek controls",
                        ));
                    }
                    Ok(())
                }
                Self::Oscillator(oscillator) => {
                    oscillator.validate(output_rate)?;
                    if options.start_seconds != 0.0 || options.looping || options.loop_region.is_some()
                    {
                        return Err(AudioError::InvalidParameter {
                            name: "oscillator",
                            reason: "live oscillators have no clip to seek or loop",
                        });
                    }
                    Ok(())
                }
            }
        }
    }

    pub(super) fn format(self, output_rate: u32) -> (u32, u64) {
        match self {
            Self::Clip(clip) => (
                clip.sample_rate,
                match &clip.data {
                    AudioClipData::Buffer(data) => (data.len() / usize::from(clip.channels)) as u64,
                    AudioClipData::Streaming { .. } => clip.frames,
                },
            ),
            Self::Oscillator(_) | Self::Granular(..) | Self::Graph(_) | Self::Midi(..) => {
                (output_rate, 0)
            }
        }
    }
    pub(super) fn clip(self) -> Option<&'a AudioClip> {
        match self {
            Self::Clip(clip) => Some(clip),
            _ => None,
        }
    }
    pub(super) fn oscillator(self) -> Option<OscillatorOptions> {
        match self {
            Self::Oscillator(options) => Some(options),
            _ => None,
        }
    }
}

impl AudioState {
    pub fn play_oscillator(
        &mut self,
        oscillator: OscillatorOptions,
        options: &PlayOptions,
    ) -> Result<VoiceId, AudioError> {
        self.play_source(StartSource::Oscillator(oscillator), options)
    }
    pub fn oscillator(&self, voice: VoiceId) -> Result<OscillatorOptions, AudioError> {
        self.tracked(voice)?
            .oscillator
            .ok_or(AudioError::InvalidParameter {
                name: "voice",
                reason: "is not a live oscillator",
            })
    }
    /// Change the waveform or frequency without restarting phase. Changing
    /// the noise seed restarts only the noise sequence.
    pub fn set_oscillator(
        &mut self,
        voice_id: VoiceId,
        oscillator: OscillatorOptions,
    ) -> Result<(), AudioError> {
        oscillator.validate(self.clock.sample_rate())?;
        self.oscillator(voice_id)?;
        self.send_control(AudioCommand::SetOscillator {
            voice_id,
            oscillator,
        })?;
        self.tracked_voices
            .get_mut(&voice_id)
            .expect("validated oscillator")
            .oscillator = Some(oscillator);
        Ok(())
    }

    /// Set phase to a fraction of one cycle in [0, 1) at the next command boundary.
    /// A scheduled or paused oscillator keeps this phase until it renders again.
    /// Playback position, effect state, and the noise sequence are unchanged.
    pub fn reset_oscillator_phase(
        &mut self,
        voice_id: VoiceId,
        phase: f64,
    ) -> Result<(), AudioError> {
        acacia_audio_mixer::voice::oscillator::Oscillator::validate_phase(phase)?;
        self.oscillator(voice_id)?;
        self.send_control(AudioCommand::ResetOscillatorPhase { voice_id, phase })
    }
}
