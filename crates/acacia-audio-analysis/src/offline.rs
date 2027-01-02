use acacia_audio_core::memory::AudioMemoryInternal;
#[cfg(feature = "test-support")]
pub mod taps;
#[cfg(not(feature = "test-support"))]
mod taps;
use taps::Taps;

use acacia_audio_codec::stream::decoder::storage::PreparedDecoder;

use crate::AudioEnvelopeOptions;
use acacia_audio_codec::AudioDecoder;
use acacia_audio_codec::stream::source::StreamSource;
use acacia_audio_core::{AudioClip, AudioClipData, AudioError};
use std::sync::Arc;

#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct AudioClipAnalysisOptions {
    /// Inclusive source frame; analyzer history begins here without preceding PCM.
    pub start_frame: u64,
    /// Exclusive source frame, or the end of the clip when omitted.
    pub end_frame: Option<u64>,
    pub loudness: bool,
    pub envelope: Option<AudioEnvelopeOptions>,
    #[cfg(feature = "analysis")]
    pub spectrum: Option<crate::AudioSpectrumOptions>,
    #[cfg(feature = "analysis")]
    pub constant_q: Option<crate::AudioConstantQOptions>,
    #[cfg(feature = "analysis")]
    pub onset: Option<crate::AudioOnsetOptions>,
}

impl AudioClipAnalysisOptions {
    /// Replaces [`Self::start_frame`].
    pub fn with_start_frame(mut self, start_frame: u64) -> Self {
        self.start_frame = start_frame;
        self
    }

    /// Replaces [`Self::end_frame`].
    pub fn with_end_frame(mut self, end_frame: u64) -> Self {
        self.end_frame = Some(end_frame);
        self
    }

    /// Replaces [`Self::loudness`].
    pub fn with_loudness(mut self, loudness: bool) -> Self {
        self.loudness = loudness;
        self
    }

    /// Replaces [`Self::envelope`].
    pub fn with_envelope(mut self, envelope: AudioEnvelopeOptions) -> Self {
        self.envelope = Some(envelope);
        self
    }

    /// Replaces [`Self::spectrum`].
    #[cfg(feature = "analysis")]
    pub fn with_spectrum(mut self, spectrum: crate::AudioSpectrumOptions) -> Self {
        self.spectrum = Some(spectrum);
        self
    }

    /// Replaces [`Self::constant_q`].
    #[cfg(feature = "analysis")]
    pub fn with_constant_q(mut self, constant_q: crate::AudioConstantQOptions) -> Self {
        self.constant_q = Some(constant_q);
        self
    }

    /// Replaces [`Self::onset`].
    #[cfg(feature = "analysis")]
    pub fn with_onset(mut self, onset: crate::AudioOnsetOptions) -> Self {
        self.onset = Some(onset);
        self
    }
}

impl AudioClipAnalysisOptions {
    /// A range with loudness and envelope settings and no spectral or onset
    /// analysis, whichever features are on.
    pub fn new(
        start_frame: u64,
        end_frame: Option<u64>,
        loudness: bool,
        envelope: Option<AudioEnvelopeOptions>,
    ) -> Self {
        Self {
            start_frame,
            end_frame,
            loudness,
            envelope,
            #[cfg(feature = "analysis")]
            spectrum: None,
            #[cfg(feature = "analysis")]
            constant_q: None,
            #[cfg(feature = "analysis")]
            onset: None,
        }
    }
}

impl Default for AudioClipAnalysisOptions {
    fn default() -> Self {
        Self::new(0, None, true, None)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioClipAnalysisState {
    Ready = 0,
    Running = 1,
    Finished = 2,
    Failed = 3,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct AudioClipAnalysisProgress {
    /// Selected range origin. Counts below are relative to this source frame.
    pub start_frame: u64,
    pub processed_frames: u64,
    pub total_frames: Option<u64>,
    pub sample_rate: u32,
    pub channels: u16,
    pub state: AudioClipAnalysisState,
    /// Highest absolute sample in all processed channels (not true peak).
    pub peak: f32,
    /// RMS across all processed samples, before channel mixing or weighting.
    pub rms: f32,
}

enum Source {
    Buffer { samples: Arc<[f32]>, offset: usize },
    Decoder(Box<dyn AudioDecoder>),
}

impl Source {
    fn read(&mut self, out: &mut [f32], frames: usize, channels: usize) -> Result<usize, AudioError> {
        match self {
            Self::Buffer { samples, offset } => {
                let samples_to_read = (frames * channels).min(samples.len() - *offset);
                out[..samples_to_read].copy_from_slice(&samples[*offset..*offset + samples_to_read]);
                *offset += samples_to_read;
                Ok(samples_to_read / channels)
            }
            Self::Decoder(decoder) => decoder.decode(out, frames),
        }
    }

    fn seek(&mut self, frame: u64, channels: usize) -> Result<u64, AudioError> {
        match self {
            Self::Buffer { samples, offset } => {
                let position = usize::try_from(frame)
                    .ok()
                    .and_then(|frame| frame.checked_mul(channels))
                    .filter(|position| *position <= samples.len())
                    .ok_or_else(invalid_range)?;
                *offset = position;
                Ok(frame)
            }
            Self::Decoder(decoder) => decoder.seek(frame),
        }
    }

    fn at_end(&self) -> bool {
        matches!(self, Self::Buffer { samples, offset } if *offset == samples.len())
    }
}

/// Incremental offline analysis at the clip's native rate. No playback device,
/// world, or mixer is required. Move it to a worker or call bounded steps from
/// the application. Dropping the object releases its decoder and results.
pub struct AudioClipAnalysis {
    source: Source,
    buffer: Box<[f32]>,
    progress: AudioClipAnalysisProgress,
    squares: f64,
    skip_frames: u64,
    end_frame: Option<u64>,
    error: Option<String>,
    taps: Taps,
    _memory: acacia_audio_core::AudioMemory,
    _reservation: acacia_audio_core::memory::MemoryReservation,
}

impl AudioClipAnalysis {
    pub fn new(
        clip: &AudioClip,
        options: &AudioClipAnalysisOptions,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, AudioError> {
        if !acacia_audio_core::engine::load_type_matches_data(clip)
            || clip.sample_rate == 0
            || !(1..=64).contains(&clip.channels)
        {
            return Err(AudioError::InvalidClipMetadata);
        }
        if options.end_frame.is_some_and(|end| end < options.start_frame) {
            return Err(invalid_range());
        }
        let buffer_samples = 1024 * usize::from(clip.channels);
        let reservation = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Analysis,
            (size_of::<Self>() + buffer_samples * size_of::<f32>()) as u64,
        )?;
        let layout = clip.speaker_layout()?;
        let taps = Taps::new(options, clip.sample_rate, &layout, memory)?;
        let (mut source, source_frames) = match acacia_audio_core::engine::clip_data(clip) {
            AudioClipData::Buffer(samples) => {
                if !samples.len().is_multiple_of(usize::from(clip.channels)) {
                    return Err(AudioError::InvalidClipMetadata);
                }
                (
                    Source::Buffer {
                        samples: Arc::clone(samples),
                        offset: 0,
                    },
                    Some((samples.len() / usize::from(clip.channels)) as u64),
                )
            }
            AudioClipData::Streaming { path, codec, encoded } => {
                let source = encoded.as_ref().map_or_else(
                    || StreamSource::Path(path.clone()),
                    |bytes| StreamSource::Bytes(Arc::clone(bytes)),
                );
                let decoder =
                    PreparedDecoder::new(*codec, source, Some((clip.sample_rate, clip.channels)), Some(memory))?
                        .open(acacia_audio_codec::stream::buffers::default_read_chunk_bytes())?;
                if decoder.channels() != clip.channels || decoder.sample_rate() != clip.sample_rate {
                    return Err(AudioError::InvalidClipMetadata);
                }
                let total = decoder.total_frames();
                (Source::Decoder(decoder), total)
            }
        };
        if source_frames
            .is_some_and(|total| options.start_frame > total || options.end_frame.is_some_and(|end| end > total))
        {
            return Err(invalid_range());
        }
        let end_frame = options.end_frame.or(source_frames);
        let total_frames = end_frame.map(|end| end - options.start_frame);
        let actual = if options.start_frame != 0 && total_frames != Some(0) {
            source.seek(options.start_frame, usize::from(clip.channels))?
        } else {
            options.start_frame
        };
        let skip_frames = options
            .start_frame
            .checked_sub(actual)
            .ok_or_else(|| AudioError::Decode("decoder seek passed the selected range start".into()))?;
        memory.admit([clip])?;
        Ok(Self {
            source,
            buffer: vec![0.0; buffer_samples].into_boxed_slice(),
            progress: AudioClipAnalysisProgress {
                start_frame: options.start_frame,
                processed_frames: 0,
                total_frames,
                sample_rate: clip.sample_rate,
                channels: clip.channels,
                state: AudioClipAnalysisState::Ready,
                peak: 0.0,
                rms: 0.0,
            },
            squares: 0.0,
            skip_frames,
            end_frame,
            error: None,
            taps,
            _memory: memory.clone(),
            _reservation: reservation,
        })
    }

    pub fn progress(&self) -> AudioClipAnalysisProgress {
        self.progress
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Decode at most max_frames (1..=65536), including codec seek preroll.
    /// Snapshots use original source frames; preroll contributes no analysis.
    /// Poll onset events between steps to avoid a full bounded queue.
    pub fn step(&mut self, max_frames: usize) -> Result<AudioClipAnalysisProgress, AudioError> {
        if !(1..=65_536).contains(&max_frames) {
            return Err(AudioError::InvalidParameter {
                name: "max_frames",
                reason: "must be in 1..=65536",
            });
        }
        if let Some(error) = &self.error {
            return Err(AudioError::Decode(error.clone()));
        }
        if self.progress.state == AudioClipAnalysisState::Finished {
            return Ok(self.progress);
        }
        self.progress.state = AudioClipAnalysisState::Running;
        if let Err(error) = self.process(max_frames) {
            self.progress.state = AudioClipAnalysisState::Failed;
            self.error = Some(error.to_string());
            return Err(error);
        }
        Ok(self.progress)
    }

    fn process(&mut self, max_frames: usize) -> Result<(), AudioError> {
        let channels = usize::from(self.progress.channels);
        if self.progress.total_frames == Some(self.progress.processed_frames) {
            self.finish();
            return Ok(());
        }
        let mut remaining = max_frames;
        while remaining > 0 {
            let source_frame = self.progress.start_frame + self.progress.processed_frames;
            let available = if self.skip_frames != 0 {
                self.skip_frames
            } else {
                self.end_frame.unwrap_or(u64::MAX).saturating_sub(source_frame)
            };
            let limit = remaining.min(1024).min(available.min(usize::MAX as u64) as usize);
            if limit == 0 {
                self.finish();
                break;
            }
            let frames = self
                .source
                .read(&mut self.buffer[..limit * channels], limit, channels)?;
            if frames > limit {
                return Err(AudioError::Decode("decoder exceeded its requested frame count".into()));
            }
            if frames == 0 {
                if self.skip_frames != 0 || self.end_frame.is_some_and(|end| source_frame < end) {
                    return Err(AudioError::Decode("clip ended before the selected range".into()));
                }
                self.finish();
                break;
            }
            remaining -= frames;
            if self.skip_frames != 0 {
                self.skip_frames -= frames as u64;
                continue;
            }
            let samples = &self.buffer[..frames * channels];
            if samples.iter().any(|sample| !sample.is_finite()) {
                return Err(AudioError::Decode("offline analysis encountered non-finite PCM".into()));
            }
            self.taps
                .analyze(samples, channels, self.progress.sample_rate, source_frame);
            for &sample in samples {
                self.progress.peak = self.progress.peak.max(sample.abs());
                self.squares += f64::from(sample).powi(2);
            }
            self.progress.processed_frames += frames as u64;
            self.progress.rms = (self.squares / self.progress.processed_frames as f64 / channels as f64).sqrt() as f32;
            if self.progress.total_frames == Some(self.progress.processed_frames) || self.source.at_end() {
                self.finish();
                break;
            }
        }
        Ok(())
    }

    fn finish(&mut self) {
        self.progress.total_frames = Some(self.progress.processed_frames);
        self.progress.state = AudioClipAnalysisState::Finished;
        self.taps.finish(
            self.progress.start_frame + self.progress.processed_frames,
            self.progress.sample_rate,
        );
    }
}

fn invalid_range() -> AudioError {
    AudioError::InvalidParameter {
        name: "offline analysis range",
        reason: "must be ordered source frames within the clip",
    }
}

#[cfg(test)]
#[path = "tests/offline_range.rs"]
mod range_tests;

#[cfg(test)]
#[path = "tests/offline.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/offline_memory.rs"]
mod memory_tests;
