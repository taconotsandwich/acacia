use crate::AudioPcmFormat;
use acacia_audio_capture_api::AudioStreamCursor;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::Validate;
use acacia_audio_core::{AudioBusId, AudioConcurrencyOptions, AudioError, AudioRenderState, AudioVoiceId};
use acacia_audio_spatial::AudioAmbisonicOptions;

#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct AudioPcmStreamOptions {
    pub ambisonic: Option<AudioAmbisonicOptions>,
    pub concurrency: AudioConcurrencyOptions,
    pub sample_rate: u32,
    pub channels: u16,
    /// Ring capacity in milliseconds. Playback starts when a quarter is full,
    /// or when `finish` publishes a shorter final block.
    pub latency_ms: u32,
    pub bus: AudioBusId,
    pub volume: f32,
    pub priority: acacia_audio_core::AudioPriority,
    pub fade_in: AudioFade,
}

impl AudioPcmStreamOptions {
    /// Replaces [`Self::ambisonic`].
    pub fn with_ambisonic(mut self, ambisonic: AudioAmbisonicOptions) -> Self {
        self.ambisonic = Some(ambisonic);
        self
    }

    /// Replaces [`Self::concurrency`].
    pub fn with_concurrency(mut self, concurrency: AudioConcurrencyOptions) -> Self {
        self.concurrency = concurrency;
        self
    }

    /// Replaces [`Self::sample_rate`].
    pub fn with_sample_rate(mut self, sample_rate: u32) -> Self {
        self.sample_rate = sample_rate;
        self
    }

    /// Replaces [`Self::channels`].
    pub fn with_channels(mut self, channels: u16) -> Self {
        self.channels = channels;
        self
    }

    /// Replaces [`Self::latency_ms`].
    pub fn with_latency_ms(mut self, latency_ms: u32) -> Self {
        self.latency_ms = latency_ms;
        self
    }

    /// Replaces [`Self::bus`].
    pub fn with_bus(mut self, bus: AudioBusId) -> Self {
        self.bus = bus;
        self
    }

    /// Replaces [`Self::volume`].
    pub fn with_volume(mut self, volume: f32) -> Self {
        self.volume = volume;
        self
    }

    /// Replaces [`Self::priority`].
    pub fn with_priority(mut self, priority: acacia_audio_core::AudioPriority) -> Self {
        self.priority = priority;
        self
    }

    /// Replaces [`Self::fade_in`].
    pub fn with_fade_in(mut self, fade_in: AudioFade) -> Self {
        self.fade_in = fade_in;
        self
    }
}

impl Default for AudioPcmStreamOptions {
    fn default() -> Self {
        Self {
            ambisonic: None,
            concurrency: Default::default(),
            sample_rate: 48_000,
            channels: 2,
            latency_ms: 120,
            bus: AudioBusId::MASTER,
            volume: 1.0,
            priority: acacia_audio_core::AudioPriority::default(),
            fade_in: AudioFade::IMMEDIATE,
        }
    }
}

impl Validate for AudioPcmStreamOptions {
    fn validate(&self) -> Result<(), AudioError> {
        self.concurrency.validate()?;
        if let Some(options) = self.ambisonic {
            acacia_audio_spatial::engine::normalized_ambisonic_options(options)?;
            if self.channels != 4 {
                return Err(invalid("ambisonic stream", "requires four source channels"));
            }
        }
        let samples = u64::from(self.sample_rate) * u64::from(self.latency_ms);
        let samples = samples.div_ceil(1000).saturating_mul(u64::from(self.channels));
        if self.sample_rate == 0
            || self.channels == 0
            || self.channels > 64
            || self.latency_ms == 0
            || samples > 1_048_576
        {
            return Err(invalid(
                "format",
                "nonzero rate/latency, 1..=64 channels, and at most 1048576 buffered samples required",
            ));
        }
        if !self.volume.is_finite() || self.volume < 0.0 {
            return Err(invalid("volume", "must be finite and non-negative"));
        }
        self.fade_in.validate()
    }
}

#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct AudioPcmStreamStatus {
    pub capacity_frames: usize,
    pub buffered_frames: usize,
    pub writable_frames: usize,
    pub underrun_frames: u64,
    pub generation: u64,
    pub cursor: Option<AudioStreamCursor>,
    pub finished: bool,
    pub voice_finished: bool,
}

pub trait AudioPcmStreamCompletionState: std::fmt::Debug + Send + Sync {
    fn voice_finished(&self) -> bool;

    fn stopped(&self) -> bool;

    fn playback_state(&self) -> AudioRenderState;

    fn position_seconds(&self) -> f64;
}

#[derive(Clone, Debug)]
pub struct AudioPcmStreamCompletion {
    state: std::sync::Arc<dyn AudioPcmStreamCompletionState>,
}

impl AudioPcmStreamCompletion {
    pub fn new(state: impl AudioPcmStreamCompletionState + 'static) -> Self {
        Self {
            state: std::sync::Arc::new(state),
        }
    }

    pub fn voice_finished(&self) -> bool {
        self.state.voice_finished()
    }

    pub fn stopped(&self) -> bool {
        self.state.stopped()
    }

    pub fn playback_state(&self) -> AudioRenderState {
        self.state.playback_state()
    }

    pub fn position_seconds(&self) -> f64 {
        self.state.position_seconds()
    }
}

pub trait AudioPcmStreamBackend: std::fmt::Debug + Send {
    fn voice(&self) -> AudioVoiceId;

    fn format(&self) -> AudioPcmFormat;

    fn capacity_frames(&self) -> usize;

    fn buffered_frames(&self) -> usize;

    fn underrun_frames(&self) -> u64;

    fn generation(&self) -> u64;

    fn cursor(&self) -> Option<AudioStreamCursor>;

    fn completion(&self) -> AudioPcmStreamCompletion;

    fn write_interleaved(&mut self, samples: &[f32]) -> usize;

    fn try_resize_buffer(&mut self, capacity_frames: usize) -> Result<bool, AudioError>;

    fn flush(&mut self) -> u64;

    fn finish(&mut self);
}

/// A bounded PCM writer attached to a normal mixer voice. Dropping the writer
/// finishes its current generation; queued audio drains before the voice ends.
/// Calls run on a control thread. The mixer supplies the voice backend.
#[derive(Debug)]
pub struct AudioPcmStream {
    pub(crate) backend: Box<dyn AudioPcmStreamBackend>,
    pub(crate) completion: AudioPcmStreamCompletion,
    pub(crate) finished: bool,
}

impl AudioPcmStream {
    pub fn format(&self) -> AudioPcmFormat {
        self.backend.format()
    }
    pub fn status(&self) -> AudioPcmStreamStatus {
        let capacity_frames = self.backend.capacity_frames();
        let buffered_frames = self.backend.buffered_frames();
        let voice_finished = self.completion.voice_finished();
        AudioPcmStreamStatus {
            capacity_frames,
            buffered_frames,
            writable_frames: if self.finished || voice_finished {
                0
            } else {
                capacity_frames.saturating_sub(buffered_frames)
            },
            underrun_frames: self.backend.underrun_frames(),
            generation: self.backend.generation(),
            cursor: self.backend.cursor(),
            finished: self.finished,
            voice_finished,
        }
    }
    /// Write as many whole interleaved frames as fit. Partial trailing frames
    /// are ignored, as with `StreamingVoiceProducer::write_interleaved`.
    pub fn write_interleaved(&mut self, samples: &[f32]) -> usize {
        if self.completion.voice_finished() {
            return 0;
        }
        self.backend.write_interleaved(samples)
    }
    /// Preserve queued PCM while replacing its ring on the control thread.
    /// Returns false if a previous resize is pending or unread frames do not
    /// yet fit. The new capacity is used by the consumer at its next read.
    pub fn try_resize_buffer(&mut self, capacity_frames: usize) -> Result<bool, AudioError> {
        if self.finished || self.completion.voice_finished() {
            return Err(invalid("stream", "cannot resize a finished stream"));
        }
        if capacity_frames == 0 || capacity_frames > 1_048_576 / usize::from(self.format().channels) {
            return Err(invalid("capacity_frames", "requires 1..=1048576 buffered samples"));
        }
        self.backend.try_resize_buffer(capacity_frames)
    }
    /// Discard buffered PCM and start a fresh generation. A voice that has
    /// already ended cannot restart; open another stream instead.
    pub fn flush(&mut self) -> Result<u64, AudioError> {
        if self.finished || self.completion.voice_finished() {
            return Err(invalid("stream", "cannot flush a finished stream"));
        }
        Ok(self.backend.flush())
    }
    pub fn finish(&mut self) {
        self.finished = true;
        self.backend.finish();
    }
}

impl Drop for AudioPcmStream {
    fn drop(&mut self) {
        self.finish();
    }
}
fn invalid(name: &'static str, reason: &'static str) -> AudioError {
    AudioError::InvalidParameter { name, reason }
}

#[cfg(test)]
#[path = "tests/push.rs"]
mod tests;
