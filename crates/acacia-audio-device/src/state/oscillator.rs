use super::AudioState;
use acacia_audio_core::engine::Validate;
use acacia_audio_core::engine::ValidateAt;
use acacia_audio_core::{AudioClip, AudioClipData, AudioError, AudioVoiceId};
use acacia_audio_midi::sampler::options::MidiSamplerOptionsInternal;
use acacia_audio_mixer::{command::AudioCommand, state::options::AudioPlayOptions};
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;
use acacia_audio_voice::voice::oscillator::OscillatorInternal;
#[derive(Clone, Copy)]
pub(crate) enum StartSource<'a> {
    Clip(&'a AudioClip),
    Midi(
        &'a acacia_audio_midi::bank::MidiSampleBank,
        Option<&'a acacia_audio_midi::file::MidiFileTimeline>,
        acacia_audio_midi::sampler::MidiSamplerOptions,
    ),
    Graph(&'a acacia_audio_source_graph::AudioSourceGraph),
    Oscillator(AudioOscillatorOptions),
    Granular(&'a AudioClip, acacia_audio_voice::voice::granular::AudioGranularOptions),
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
                    ("audio", acacia_audio_source_graph::AudioGraphSignal::Audio { channels }) => Some(channels),
                    _ => None,
                })
                .expect("prepared graph has an audio output"),
        }
    }
    pub(super) fn validate(self, output_rate: u32, options: &AudioPlayOptions) -> Result<(), AudioError> {
        match self {
            Self::Clip(clip) => acacia_audio_core::validate_clip(clip, output_rate),
            Self::Midi(_, timeline, sampler) => {
                sampler.validate_timeline(timeline, output_rate)?;
                if options.start_time != 0.0 || options.looping || options.loop_region.is_some() {
                    return Err(AudioError::InvalidParameter {
                        name: "MIDI sampler",
                        reason: "use MIDI timeline controls for seek and looping",
                    });
                }
                Ok(())
            }
            Self::Graph(graph) => {
                if graph.sample_rate() != output_rate
                    || options.start_time != 0.0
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
                acacia_audio_voice::voice::granular::validate_clip(clip)?;
                granular.validate()?;
                if options.start_time != 0.0 || options.looping || options.loop_region.is_some() {
                    return Err(acacia_audio_voice::voice::granular::invalid(
                        "granular",
                        "use granular looping and seek controls",
                    ));
                }
                Ok(())
            }
            Self::Oscillator(oscillator) => {
                oscillator.validate_at(output_rate)?;
                if options.start_time != 0.0 || options.looping || options.loop_region.is_some() {
                    return Err(AudioError::InvalidParameter {
                        name: "oscillator",
                        reason: "live oscillators have no clip to seek or loop",
                    });
                }
                Ok(())
            }
        }
    }

    pub(super) fn format(self, output_rate: u32) -> (u32, u64) {
        match self {
            Self::Clip(clip) => (
                clip.sample_rate,
                match acacia_audio_core::engine::clip_data(clip) {
                    AudioClipData::Buffer(data) => (data.len() / usize::from(clip.channels)) as u64,
                    AudioClipData::Streaming { .. } => clip.frames,
                },
            ),
            Self::Oscillator(_) | Self::Granular(..) | Self::Graph(_) | Self::Midi(..) => (output_rate, 0),
        }
    }
    pub(super) fn clip(self) -> Option<&'a AudioClip> {
        match self {
            Self::Clip(clip) => Some(clip),
            _ => None,
        }
    }
    pub(super) fn oscillator(self) -> Option<AudioOscillatorOptions> {
        match self {
            Self::Oscillator(options) => Some(options),
            _ => None,
        }
    }
}

impl AudioState {
    pub fn play_oscillator(
        &mut self,
        oscillator: AudioOscillatorOptions,
        options: &impl acacia_audio_mixer_control::preset::PlayPresetOptions,
    ) -> Result<AudioVoiceId, AudioError> {
        self.play_source(StartSource::Oscillator(oscillator), options)
    }
    pub fn oscillator(&self, voice: AudioVoiceId) -> Result<AudioOscillatorOptions, AudioError> {
        self.tracked(voice)?.oscillator.ok_or(AudioError::InvalidParameter {
            name: "voice",
            reason: "is not a live oscillator",
        })
    }
    /// Change the waveform or frequency without restarting phase. Changing
    /// the noise seed restarts only the noise sequence.
    pub fn set_oscillator(
        &mut self,
        voice_id: AudioVoiceId,
        oscillator: AudioOscillatorOptions,
    ) -> Result<(), AudioError> {
        oscillator.validate_at(self.clock.sample_rate())?;
        self.oscillator(voice_id)?;
        self.send_control(AudioCommand::SetOscillator { voice_id, oscillator })?;
        self.tracked_voices
            .get_mut(&voice_id)
            .expect("validated oscillator")
            .oscillator = Some(oscillator);
        Ok(())
    }

    /// Set phase to a fraction of one cycle in [0, 1) at the next command boundary.
    /// A scheduled or paused oscillator keeps this phase until it renders again.
    /// Playback position, effect state, and the noise sequence are unchanged.
    pub fn reset_oscillator_phase(&mut self, voice_id: AudioVoiceId, phase: f64) -> Result<(), AudioError> {
        acacia_audio_voice::voice::oscillator::Oscillator::validate_phase(phase)?;
        self.oscillator(voice_id)?;
        self.send_control(AudioCommand::ResetOscillatorPhase { voice_id, phase })
    }
}
