use crate::AudioPcmFormat;
use acacia_audio_capture_api::StreamingVoiceCursor;
use acacia_audio_clock::Fade;
use acacia_audio_core::{AudioError, BusId, ConcurrencyOptions, VoiceId};
use acacia_audio_spatial::AmbisonicOptions;

#[derive(Debug, Clone)]
pub struct AudioPcmStreamOptions {
    pub ambisonic: Option<AmbisonicOptions>,
    pub concurrency: ConcurrencyOptions,
    pub sample_rate: u32,
    pub channels: u16,
    /// Ring capacity in milliseconds. Playback starts when a quarter is full,
    /// or when `finish` publishes a shorter final block.
    pub latency_ms: u32,
    pub bus: BusId,
    pub volume: f32,
    pub priority: u8,
    pub fade_in: Fade,
}

impl Default for AudioPcmStreamOptions {
    fn default() -> Self {
        Self {
            ambisonic: None,
            concurrency: Default::default(),
            sample_rate: 48_000,
            channels: 2,
            latency_ms: 120,
            bus: BusId(0),
            volume: 1.0,
            priority: 128,
            fade_in: Fade::NONE,
        }
    }
}

impl AudioPcmStreamOptions {
    pub fn validate(&self) -> Result<(), AudioError> {
        self.concurrency.validate()?;
        if let Some(options) = self.ambisonic {
            options.validate()?;
            if self.channels != 4 {
                return Err(invalid("ambisonic stream", "requires four source channels"));
            }
        }
        let samples = u64::from(self.sample_rate) * u64::from(self.latency_ms);
        let samples = samples
            .div_ceil(1000)
            .saturating_mul(u64::from(self.channels));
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
pub struct AudioPcmStreamStatus {
    pub capacity_frames: usize,
    pub buffered_frames: usize,
    pub writable_frames: usize,
    pub underrun_frames: u64,
    pub generation: u64,
    pub cursor: Option<StreamingVoiceCursor>,
    pub finished: bool,
    pub voice_finished: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioPcmStreamPlaybackState {
    Pending,
    Scheduled,
    Playing,
    Paused,
    Stopping,
    Finished,
    Stopped,
    Rejected,
    Evicted,
    Virtualized,
}

pub trait AudioPcmStreamCompletionState: std::fmt::Debug + Send + Sync {
    fn voice_finished(&self) -> bool;

    fn stopped(&self) -> bool;

    fn playback_state(&self) -> AudioPcmStreamPlaybackState;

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

    pub fn playback_state(&self) -> AudioPcmStreamPlaybackState {
        self.state.playback_state()
    }

    pub fn position_seconds(&self) -> f64 {
        self.state.position_seconds()
    }
}

pub trait AudioPcmStreamBackend: std::fmt::Debug + Send {
    fn voice(&self) -> VoiceId;

    fn format(&self) -> AudioPcmFormat;

    fn capacity_frames(&self) -> usize;

    fn buffered_frames(&self) -> usize;

    fn underrun_frames(&self) -> u64;

    fn generation(&self) -> u64;

    fn cursor(&self) -> Option<StreamingVoiceCursor>;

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
    backend: Box<dyn AudioPcmStreamBackend>,
    completion: AudioPcmStreamCompletion,
    finished: bool,
}

impl AudioPcmStream {
    pub fn from_backend(backend: impl AudioPcmStreamBackend + 'static) -> Self {
        let completion = backend.completion();
        Self {
            backend: Box::new(backend),
            completion,
            finished: false,
        }
    }

    pub fn voice(&self) -> VoiceId {
        self.backend.voice()
    }
    pub fn format(&self) -> AudioPcmFormat {
        self.backend.format()
    }
    pub fn completion(&self) -> AudioPcmStreamCompletion {
        self.completion.clone()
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
        if capacity_frames == 0 || capacity_frames > 1_048_576 / usize::from(self.format().channels)
        {
            return Err(invalid(
                "capacity_frames",
                "requires 1..=1048576 buffered samples",
            ));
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
test_access! {

fn invalid(name: &'static str, reason: &'static str) -> AudioError {
    AudioError::InvalidParameter { name, reason }
}
}
