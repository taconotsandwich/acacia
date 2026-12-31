use super::*;
use crate::VoiceStart;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioClip, AudioClipData, AudioError};

#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
mod snapshot;
/// A graph playback node shares the voice renderer's resampler, history and
/// loop boundary handling. Its storage is prepared before entering the mixer.
#[derive(Debug)]
pub struct MixerGraphClip {
    voice: ActiveVoice,
    scratch: RenderScratch,
    sample_rate: u32,
    playing: bool,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl MixerGraphClip {
    pub fn new(
        clip: &AudioClip,
        sample_rate: u32,
        looping: bool,
        autoplay: bool,
        streams: Option<acacia_audio_voice::stream::restart::GraphStreamContext<'_>>,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Box<Self>, AudioError> {
        Self::with_source(clip, sample_rate, looping, autoplay, memory, || {
            Ok(match acacia_audio_core::engine::clip_data(clip) {
                AudioClipData::Buffer(data) => VoiceSampleSource::Buffer(Arc::clone(data)),
                AudioClipData::Streaming { .. } => {
                    let streams = streams.ok_or(AudioError::InvalidParameter {
                        name: "graph stream",
                        reason: "missing stream worker",
                    })?;
                    match streams.open(clip, looping)? {
                        acacia_audio_voice::stream::restart::GraphStream::Buffered(data) => {
                            VoiceSampleSource::Buffer(data)
                        }
                        acacia_audio_voice::stream::restart::GraphStream::Streaming(stream) => {
                            VoiceSampleSource::Stream(stream)
                        }
                    }
                }
            })
        })
    }

    pub fn with_source(
        clip: &AudioClip,
        sample_rate: u32,
        looping: bool,
        autoplay: bool,
        memory: &acacia_audio_core::AudioMemory,
        source: impl FnOnce() -> Result<VoiceSampleSource, AudioError>,
    ) -> Result<Box<Self>, AudioError> {
        acacia_audio_core::validate_clip(clip, sample_rate)?;
        let storage = memory.reserve(acacia_audio_core::AudioMemoryCategory::Dsp, size_of::<Self>() as u64)?;
        let scratch = RenderScratch::new(RenderLimits::new(1, usize::from(clip.channels)), memory)?;
        let default_mix_matrix = acacia_audio_core::PreparedMixMatrix::for_layouts(
            &clip.speaker_layout()?,
            &acacia_audio_core::AudioSpeakerLayout::for_channels(clip.channels)?,
            memory,
        )?;
        let source = source()?;
        let looping = looping && matches!(source, VoiceSampleSource::Buffer(_));
        let voice = ActiveVoice::new(
            AudioVoiceId(0),
            source,
            clip.sample_rate,
            clip.channels,
            VoiceStart {
                resample_history: acacia_audio_core::PreparedResampleHistory::new(clip.channels, memory)?,
                default_mix_matrix: Some(default_mix_matrix),
                looping,
                ..VoiceStart::default()
            },
            sample_rate,
            4.0,
        );
        Ok(Box::new(Self {
            voice,
            scratch,
            sample_rate,
            playing: autoplay,
            _storage: storage,
        }))
    }

    pub fn restart(&mut self) {
        if let VoiceSampleSource::Stream(stream) = &mut self.voice.sample_source {
            stream.restart();
            self.voice.resample_phase = 0.0;
            self.voice.resample_history.clear();
            self.voice.playback_position = 0;
        } else {
            self.voice.seek_to(0);
        }
        self.playing = true;
    }

    pub(crate) fn stop(&mut self) {
        self.playing = false;
    }
    /// Writes the next frame into `output`, one sample per channel of the
    /// clip; channels past the clip's own are silent.
    pub fn sample(&mut self, dsp_sample: u64, rate: f32, output: &mut [f32]) -> (bool, u64) {
        if !self.playing || rate <= 0.0 || !rate.is_finite() {
            output.fill(0.0);
            return (false, 0);
        }
        if matches!(&self.voice.sample_source, VoiceSampleSource::Buffer(data) if data.is_empty()) {
            self.playing = false;
            output.fill(0.0);
            return (true, 0);
        }
        let channels = usize::from(self.voice.clip_channels);
        let rate = f64::from(self.voice.clip_sample_rate) * f64::from(rate.min(4.0));
        let result = source::render_source(
            &mut self.voice,
            RenderCallbackShape {
                render_samples: true,
                frames: 1,
                channels,
                stereo_pair: (channels == 2).then_some([0, 1]),
                sample_rate: self.sample_rate,
                sample_count: channels,
                max_playback_rate: 4.0,
                dsp_sample,
                compensation_tail: 0,
                control_frame: 0,
            },
            &ListenerSet::default(),
            343.0,
            &mut self.scratch,
            Some(&[rate]),
        );
        let (finished, underruns) = match result {
            source::SourceRenderResult::Finished => (true, 0),
            source::SourceRenderResult::Rendered {
                finished,
                underrun_frames,
            } => (finished, underrun_frames),
            source::SourceRenderResult::Skipped => (false, 0),
        };
        self.playing &= !finished;
        let rendered = output.len().min(self.scratch.channel_matched.len());
        output[..rendered].copy_from_slice(&self.scratch.channel_matched[..rendered]);
        output[rendered..].fill(0.0);
        (finished, underruns)
    }
}

impl acacia_audio_source_graph::engine::clip::GraphClip for MixerGraphClip {
    fn restart(&mut self) {
        MixerGraphClip::restart(self);
    }

    fn stop(&mut self) {
        MixerGraphClip::stop(self);
    }

    fn sample(&mut self, dsp_sample: u64, rate: f32, output: &mut [f32]) -> (bool, u64) {
        MixerGraphClip::sample(self, dsp_sample, rate, output)
    }

    fn source(&self) -> acacia_audio_source_graph::engine::clip::GraphClipSource<'_> {
        match &self.voice.sample_source {
            VoiceSampleSource::Buffer(samples) => {
                acacia_audio_source_graph::engine::clip::GraphClipSource::Buffer(samples)
            }
            VoiceSampleSource::Stream(stream) => {
                acacia_audio_source_graph::engine::clip::GraphClipSource::Stream(stream)
            }
            _ => acacia_audio_source_graph::engine::clip::GraphClipSource::Unsupported,
        }
    }

    fn visit_stream_mut(
        &mut self,
        visit: &mut dyn FnMut(&mut acacia_audio_voice::voice::stream::StreamingVoiceSource) -> bool,
    ) -> bool {
        match &mut self.voice.sample_source {
            VoiceSampleSource::Stream(stream) => visit(stream),
            _ => true,
        }
    }

    fn snapshot_size(&self) -> Result<usize, acacia_audio_effects::AudioProcessorSnapshotError> {
        MixerGraphClip::snapshot_size(self)
    }

    fn write_snapshot(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, acacia_audio_effects::AudioProcessorSnapshotError> {
        MixerGraphClip::write_snapshot(self, output)
    }

    fn load_snapshot(&mut self, bytes: &[u8]) -> Result<(), acacia_audio_effects::AudioProcessorSnapshotError> {
        MixerGraphClip::load_snapshot(self, bytes)
    }
}

pub fn instantiate(
    graph: &acacia_audio_source_graph::AudioSourceGraph,
    streams: Option<acacia_audio_voice::stream::restart::GraphStreamContext<'_>>,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<Box<acacia_audio_source_graph::engine::GraphRenderer>, AudioError> {
    graph.instantiate(memory, |_, clip, looping, autoplay| {
        MixerGraphClip::new(clip, graph.sample_rate(), looping, autoplay, streams, memory)
            .map(|clip| clip as Box<dyn acacia_audio_source_graph::engine::clip::GraphClip>)
    })
}

#[cfg(test)]
#[path = "../../../tests/mixer/graph_clip_memory.rs"]
mod memory_tests;

#[cfg(test)]
#[path = "../../../tests/mixer/graph_clip_unity.rs"]
mod unity_tests;
