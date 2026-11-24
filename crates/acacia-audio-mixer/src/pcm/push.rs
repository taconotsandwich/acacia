use crate::{AudioPcmFormat, Fade, StreamingVoiceProducer, VoiceMonitor};
use acacia_audio_capture_api::StreamingVoiceCursor;
use acacia_audio_core::{AudioError, BusId, VoiceId};

#[derive(Debug, Clone)]
pub struct AudioPcmStreamOptions {
    pub ambisonic: Option<crate::AmbisonicOptions>,
    pub concurrency: crate::ConcurrencyOptions,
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

/// A bounded PCM writer attached to a normal mixer voice. Dropping the writer
/// finishes its current generation; queued audio drains before the voice ends.
/// Calls run on a control thread. A single producer may be moved between threads.
#[derive(Debug)]
pub struct AudioPcmStream {
    #[cfg(feature = "test-support")]
    pub producer: StreamingVoiceProducer,
    #[cfg(not(feature = "test-support"))]
    pub(crate) producer: StreamingVoiceProducer,
    #[cfg(feature = "test-support")]
    pub voice: VoiceId,
    #[cfg(not(feature = "test-support"))]
    pub(crate) voice: VoiceId,
    #[cfg(feature = "test-support")]
    pub monitor: VoiceMonitor,
    #[cfg(not(feature = "test-support"))]
    pub(crate) monitor: VoiceMonitor,
    #[cfg(feature = "test-support")]
    pub finished: bool,
    #[cfg(not(feature = "test-support"))]
    pub(crate) finished: bool,
}

impl AudioPcmStream {
    pub fn voice(&self) -> VoiceId {
        self.voice
    }
    pub fn monitor(&self) -> &VoiceMonitor {
        &self.monitor
    }
    pub fn format(&self) -> AudioPcmFormat {
        AudioPcmFormat {
            sample_rate: self.producer.sample_rate(),
            channels: self.producer.channels(),
        }
    }
    pub fn status(&self) -> AudioPcmStreamStatus {
        let capacity_frames = self.producer.capacity_frames();
        let buffered_frames = self.producer.buffered_frames();
        let voice_finished = self.monitor.read().state.is_terminal();
        AudioPcmStreamStatus {
            capacity_frames,
            buffered_frames,
            writable_frames: if self.finished || voice_finished {
                0
            } else {
                capacity_frames.saturating_sub(buffered_frames)
            },
            underrun_frames: self.producer.underrun_frames(),
            generation: self.producer.generation(),
            cursor: self.producer.cursor(),
            finished: self.finished,
            voice_finished,
        }
    }
    /// Write as many whole interleaved frames as fit. Partial trailing frames
    /// are ignored, as with `StreamingVoiceProducer::write_interleaved`.
    pub fn write_interleaved(&mut self, samples: &[f32]) -> usize {
        if self.monitor.read().state.is_terminal() {
            return 0;
        }
        self.producer.write_interleaved(samples)
    }
    /// Preserve queued PCM while replacing its ring on the control thread.
    /// Returns false if a previous resize is pending or unread frames do not
    /// yet fit. The new capacity is used by the consumer at its next read.
    pub fn try_resize_buffer(&mut self, capacity_frames: usize) -> Result<bool, AudioError> {
        if self.finished || self.monitor.read().state.is_terminal() {
            return Err(invalid("stream", "cannot resize a finished stream"));
        }
        if capacity_frames == 0
            || capacity_frames > 1_048_576 / usize::from(self.producer.channels())
        {
            return Err(invalid(
                "capacity_frames",
                "requires 1..=1048576 buffered samples",
            ));
        }
        self.producer.try_resize_buffer(capacity_frames)
    }
    /// Discard buffered PCM and start a fresh generation. A voice that has
    /// already ended cannot restart; open another stream instead.
    pub fn flush(&mut self) -> Result<u64, AudioError> {
        if self.finished || self.monitor.read().state.is_terminal() {
            return Err(invalid("stream", "cannot flush a finished stream"));
        }
        Ok(self.producer.flush())
    }
    pub fn finish(&mut self) {
        self.finished = true;
        self.producer.finish();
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

#[allow(clippy::too_many_arguments)]
pub trait AudioPcmStreamInternal {
    fn from_parts(
        producer: StreamingVoiceProducer,
        voice: VoiceId,
        monitor: VoiceMonitor,
        finished: bool,
    ) -> Self;
}
impl AudioPcmStreamInternal for AudioPcmStream {
    fn from_parts(
        producer: StreamingVoiceProducer,
        voice: VoiceId,
        monitor: VoiceMonitor,
        finished: bool,
    ) -> Self {
        Self {
            producer,
            voice,
            monitor,
            finished,
        }
    }
}
