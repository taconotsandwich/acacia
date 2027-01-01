use super::*;
use crate::VoiceStart;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioClip, AudioClipData, AudioError};
use acacia_audio_source_graph::playback::SourceGraphInternal as _;

#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
mod snapshot;

/// The most frames of a buffered clip rendered at once.
const MAX_BLOCK_FRAMES: usize = 64;

/// A graph playback node shares the voice renderer's resampler, history and
/// loop boundary handling. Its storage is prepared before entering the mixer.
#[derive(Debug)]
pub struct MixerGraphClip {
    voice: ActiveVoice,
    scratch: RenderScratch,
    block: Block,
    sample_rate: u32,
    playing: bool,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

/// Frames of a buffered clip rendered ahead at one source rate, held in the
/// scratch. The voice stays at the block's first frame until the block is
/// played out or left, so a rate change, stop or restart on any frame takes
/// effect on that frame.
#[derive(Debug, Default)]
struct Block {
    /// The source rate of the last block, 0 before the first.
    source_rate: f64,
    /// The frames the last block asked for. It doubles while the rate holds
    /// and starts over at one when it moves, so little is rendered in vain.
    requested: usize,
    frames: usize,
    played: usize,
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
        let limits = RenderLimits {
            max_source_channels: clip.channels,
            ..RenderLimits::new(MAX_BLOCK_FRAMES, usize::from(clip.channels))
        };
        let scratch = RenderScratch::new(limits, memory)?;
        let default_mix_matrix = acacia_audio_core::PreparedMixMatrix::for_layouts(
            &clip.speaker_layout()?,
            &acacia_audio_core::AudioSpeakerLayout::for_channels(clip.channels)?,
            memory,
        )?;
        let source = source()?;
        let looping = looping && matches!(source, VoiceSampleSource::Buffer(_));
        let voice = ActiveVoice::new(
            AudioVoiceId::from_raw(0),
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
            block: Block::default(),
            sample_rate,
            playing: autoplay,
            _storage: storage,
        }))
    }

    pub fn restart(&mut self) {
        self.block = Block::default();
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
        let source_rate = f64::from(self.voice.clip_sample_rate) * f64::from(rate.min(4.0));
        let (finished, underruns) = match &self.voice.sample_source {
            VoiceSampleSource::Buffer(_) => (self.play_buffered(source_rate, output), 0),
            _ => self.stream_frame(dsp_sample, source_rate, output),
        };
        self.playing &= !finished;
        (finished, underruns)
    }

    /// Writes the next frame of the block, rendering a new one when the last
    /// is played out or was rendered at another rate. Returns whether the clip
    /// ended with this frame.
    fn play_buffered(&mut self, source_rate: f64, output: &mut [f32]) -> bool {
        if self.block.source_rate != source_rate {
            self.leave_block();
        }
        if self.block.played == self.block.frames {
            self.render_block(source_rate);
        }
        let channels = usize::from(self.voice.clip_channels);
        let frame = self
            .scratch
            .channel_matched
            .chunks_exact(channels)
            .nth(self.block.played)
            .unwrap_or_default();
        write_frame(frame, output);
        if self.block.frames == 0 {
            return true;
        }
        self.block.played += 1;
        self.block.played == self.block.frames && self.leave_block()
    }

    fn render_block(&mut self, source_rate: f64) {
        let requested = if self.block.source_rate == source_rate {
            (self.block.requested * 2).clamp(1, MAX_BLOCK_FRAMES)
        } else {
            1
        };
        let channels = usize::from(self.voice.clip_channels);
        self.scratch.clear();
        let rates = [source_rate; MAX_BLOCK_FRAMES];
        source::render_buffer(
            &self.voice,
            frames_shape(requested, channels, self.sample_rate, 0),
            resample::SourceRates::PerFrame(&rates[..requested]),
            &mut self.scratch,
        );
        self.block = Block {
            source_rate,
            requested,
            frames: self.scratch.channel_matched.len() / channels,
            played: 0,
        };
    }

    /// Moves the voice past the frames played of the block and drops the rest.
    /// Returns whether the clip ended with the last of them.
    fn leave_block(&mut self) -> bool {
        let played = self.block.played;
        let (consumed, phase) = self.played_source_frames();
        self.block.frames = 0;
        self.block.played = 0;
        if played == 0 {
            return false;
        }
        let finished = source::advance_buffer(&mut self.voice, &self.scratch.decoded, consumed, phase);
        if finished {
            self.voice.resample_phase = 0.0;
        }
        finished
    }

    /// The source frames the played part of the block used up, and the phase
    /// past them.
    fn played_source_frames(&self) -> (usize, f64) {
        let ratio = self.block.source_rate / f64::from(self.sample_rate);
        let start = (0, self.voice.resample_phase);
        let (frames, phase) = if ratio == 1.0 && start.1 == 0.0 {
            (self.block.played, 0.0)
        } else {
            (0..self.block.played).fold(start, |(frame, phase), _| {
                resample::step_source_frame(frame, phase, ratio)
            })
        };
        let decoded = self.scratch.decoded.len() / usize::from(self.voice.clip_channels);
        let consumed = frames.min(decoded);
        (consumed, (frames - consumed) as f64 + phase)
    }

    /// Renders one frame of a streamed clip. A stream gives up the frames it
    /// is read past and what it holds changes between two frames, so none are
    /// rendered ahead.
    fn stream_frame(&mut self, dsp_sample: u64, source_rate: f64, output: &mut [f32]) -> (bool, u64) {
        let channels = usize::from(self.voice.clip_channels);
        let result = source::render_source(
            &mut self.voice,
            frames_shape(1, channels, self.sample_rate, dsp_sample),
            &ListenerSet::default(),
            343.0,
            &mut self.scratch,
            Some(&[source_rate]),
        );
        let (finished, underruns) = match result {
            source::SourceRenderResult::Finished => (true, 0),
            source::SourceRenderResult::Rendered {
                finished,
                underrun_frames,
            } => (finished, underrun_frames),
            source::SourceRenderResult::Skipped => (false, 0),
        };
        write_frame(&self.scratch.channel_matched, output);
        (finished, underruns)
    }
}

fn frames_shape(frames: usize, channels: usize, sample_rate: u32, dsp_sample: u64) -> RenderCallbackShape {
    RenderCallbackShape {
        render_samples: true,
        frames,
        channels,
        stereo_pair: (channels == 2).then_some([0, 1]),
        sample_rate,
        sample_count: frames * channels,
        max_playback_rate: 4.0,
        dsp_sample,
        compensation_tail: 0,
        control_frame: 0,
    }
}

/// Copies a rendered frame into `output`; what it does not cover is silence.
fn write_frame(frame: &[f32], output: &mut [f32]) {
    let rendered = output.len().min(frame.len());
    output[..rendered].copy_from_slice(&frame[..rendered]);
    output[rendered..].fill(0.0);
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
#[path = "../../../tests/mixer/graph_clip_blocks.rs"]
mod block_tests;

#[cfg(test)]
#[path = "../../../tests/mixer/graph_clip_memory.rs"]
mod memory_tests;

#[cfg(test)]
#[path = "../../../tests/mixer/graph_clip_unity.rs"]
mod unity_tests;
