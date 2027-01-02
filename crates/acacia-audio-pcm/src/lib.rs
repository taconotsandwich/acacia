#![forbid(unsafe_code)]

use acacia_audio_core::engine::ValidateAt;
use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_audio_analysis::AudioAnalyzer;
use acacia_audio_clock::DspClock;
use acacia_audio_core::AudioError;

pub mod clock_stamp;
pub mod definition;
pub mod engine;
#[cfg(feature = "wav")]
pub mod file_recording;
pub mod input;
#[cfg(feature = "script-bridge")]
pub mod managed;
pub mod push;
pub mod recording;
mod ring;
#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
mod snapshot;
pub mod timestamp;
#[cfg(feature = "wav")]
pub mod wave;

pub use clock_stamp::ClockStamp;
pub use definition::{PcmRecording, RecordedPcmDefinition};
pub use timestamp::{AudioPcmRead, AudioPcmReadInternal, AudioTimestampSource, CaptureBlock, CaptureTimestamp};

pub const MAX_SUBSCRIPTIONS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioPcmOptions {
    pub capacity_frames: u32,
}

impl AudioPcmOptions {
    /// Replaces [`Self::capacity_frames`].
    pub fn with_capacity_frames(mut self, capacity_frames: u32) -> Self {
        self.capacity_frames = capacity_frames;
        self
    }
}

impl Default for AudioPcmOptions {
    fn default() -> Self {
        Self { capacity_frames: 4096 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AudioPcmFormat {
    pub sample_rate: u32,
    pub channels: u16,
}

#[cfg(feature = "wav")]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum AudioCaptureFormat {
    #[default]
    Int16,
    Float32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct AudioPcmStatus {
    pub available_frames: usize,
    pub dropped_frames: u64,
    /// The source ended or this reader was stopped. Queued frames remain readable.
    pub finished: bool,
}

impl AudioPcmStatus {
    pub const fn new(available_frames: usize, dropped_frames: u64, finished: bool) -> Self {
        Self {
            available_frames,
            dropped_frames,
            finished,
        }
    }
}

#[derive(Debug, Default)]
pub struct Shared {
    closed: AtomicBool,
    finished: AtomicBool,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl Shared {
    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
    pub fn finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }
    pub(crate) fn finish(&self) {
        self.finished.store(true, Ordering::Release);
    }
}

/// One bounded, independent PCM reader. Dropping it stops this subscription;
/// it never changes playback or another subscriber's read position.
pub struct AudioPcmSubscription {
    format: AudioPcmFormat,
    reader: ring::PcmReader,
    shared: Arc<Shared>,
}

impl AudioPcmSubscription {
    pub fn format(&self) -> AudioPcmFormat {
        self.format
    }

    pub fn status(&self) -> AudioPcmStatus {
        AudioPcmStatus {
            available_frames: self.reader.available_frames(),
            dropped_frames: self.reader.overflow_frames(),
            finished: self.shared.closed() || self.shared.finished(),
        }
    }

    pub fn read(&mut self, output: &mut [f32]) -> Result<AudioPcmRead, AudioError> {
        if !output.len().is_multiple_of(usize::from(self.format.channels)) {
            return Err(AudioError::InvalidParameter {
                name: "output",
                reason: "must hold whole interleaved PCM frames",
            });
        }
        Ok(self.reader.pop_frames(output))
    }

    pub fn stop(&self) {
        self.shared.closed.store(true, Ordering::Release);
    }
}

impl Drop for AudioPcmSubscription {
    fn drop(&mut self) {
        self.stop();
    }
}
enum Sink {
    Reader(ring::PcmWriter),
    Recording(recording::Writer),
}

pub struct Tap {
    recording: PcmRecording,
    writer: Sink,
    format: AudioPcmFormat,
    shared: Arc<Shared>,
    next_sample: Option<u64>,
    reset: bool,
    source_frames: u64,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl Tap {
    pub fn shared(&self) -> Arc<Shared> {
        Arc::clone(&self.shared)
    }
    pub fn write_stamped(&mut self, samples: &[f32], timestamp: AudioPcmRead) {
        if self.open() {
            self.write_open(samples, timestamp);
        }
    }

    fn open(&mut self) -> bool {
        let mut state = (self.shared.closed(), self.shared.finished());
        state = self.recording.pcm_state(state);
        if self.recording.replaying() {
            self.shared.closed.store(state.0, Ordering::Release);
            self.shared.finished.store(state.1, Ordering::Release);
        }
        !state.0 && !state.1
    }

    fn write_open(&mut self, samples: &[f32], timestamp: AudioPcmRead) {
        match &mut self.writer {
            Sink::Reader(writer) => writer.write_stamped_observed(samples, timestamp, |frames, accepted| {
                self.recording.pcm_write(frames, accepted)
            }),
            Sink::Recording(writer) => self
                .recording
                .clip_write(|expected| writer.write(samples, timestamp, expected)),
        }
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        self.shared.finished.store(true, Ordering::Release);
    }
}

impl AudioAnalyzer for Tap {
    fn analyze(&mut self, samples: &[f32], channels: usize, sample_rate: u32, start_sample: u64) {
        self.recording
            .observe(samples.len(), channels, sample_rate, start_sample, false);
        if !self.open() {
            return;
        }
        if channels != usize::from(self.format.channels) || sample_rate != self.format.sample_rate {
            self.shared.finished.store(true, Ordering::Release);
            return;
        }
        let frames = samples.len() / channels;
        let discontinuous =
            std::mem::take(&mut self.reset) || self.next_sample.is_some_and(|next| next != start_sample);
        self.write_open(
            samples,
            AudioPcmRead {
                source_frame: self.source_frames,
                dsp_sample: start_sample,
                dsp_sample_rate: sample_rate,
                host_time_nanos: (u128::from(start_sample) * 1_000_000_000 / u128::from(sample_rate))
                    .min(u128::from(u64::MAX)) as u64,
                timestamp_source: AudioTimestampSource::Dsp,
                discontinuous,
                ..Default::default()
            },
        );
        self.next_sample = Some(start_sample.saturating_add(frames as u64));
        self.source_frames = self.source_frames.saturating_add(frames as u64);
    }
    fn reset(&mut self) {
        self.recording.used();
        self.reset = true;
    }
    fn finish(&self) {
        self.shared.finished.store(true, Ordering::Release);
    }
    fn name(&self) -> &'static str {
        "PCM subscription"
    }
    fn recording(&self) -> Option<&dyn acacia_audio_capture_api::AnalyzerRecordingState> {
        Some(&self.recording)
    }
    fn recording_mut(&mut self) -> Option<&mut dyn acacia_audio_capture_api::AnalyzerRecordingState> {
        Some(&mut self.recording)
    }
    fn snapshot_size(&self) -> Result<usize, acacia_audio_effects::AudioProcessorSnapshotError> {
        self.saved_size()
    }
    fn write_snapshot(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, acacia_audio_effects::AudioProcessorSnapshotError> {
        self.write_saved(output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), acacia_audio_effects::AudioProcessorSnapshotError> {
        self.restore_saved(input)
    }
}

impl ValidateAt<AudioPcmFormat> for AudioPcmOptions {
    type Output = ();

    fn validate_at(&self, format: AudioPcmFormat) -> Result<Self::Output, AudioError> {
        let options = self;
        if options.capacity_frames == 0 || options.capacity_frames > 1_048_576 {
            return Err(AudioError::InvalidParameter {
                name: "capacity_frames",
                reason: "must be in 1..=1048576",
            });
        }
        validate_format(format)?;
        Ok(())
    }
}

pub fn subscribe(
    format: AudioPcmFormat,
    clock: Arc<DspClock>,
    options: AudioPcmOptions,
    memory: Option<&acacia_audio_core::AudioMemory>,
) -> Result<(Tap, AudioPcmSubscription), AudioError> {
    subscribe_with_capacity(
        format,
        clock,
        options,
        (options.capacity_frames as usize, options.capacity_frames as usize),
        memory,
    )
}

pub fn subscribe_with_capacity(
    format: AudioPcmFormat,
    clock: Arc<DspClock>,
    options: AudioPcmOptions,
    capacity: (usize, usize),
    memory: Option<&acacia_audio_core::AudioMemory>,
) -> Result<(Tap, AudioPcmSubscription), AudioError> {
    options.validate_at(format)?;
    if capacity
        .0
        .checked_mul(usize::from(format.channels))
        .is_none_or(|samples| samples > isize::MAX as usize / size_of::<f32>())
    {
        return Err(AudioError::InvalidParameter {
            name: "capacity_frames",
            reason: "PCM storage size overflow",
        });
    }
    let mut reservation = memory
        .map(|memory| {
            memory.reserve(
                acacia_audio_core::AudioMemoryCategory::Analysis,
                (size_of::<Tap>() + size_of::<Shared>()) as u64,
            )
        })
        .transpose()?;
    let shared_reservation = reservation
        .as_mut()
        .map(|reservation| reservation.split(size_of::<Shared>() as u64));
    let (writer, reader) = ring::pcm_ring(
        capacity.0.max(1),
        capacity.1.max(1),
        usize::from(format.channels),
        format.sample_rate,
        clock,
        memory,
    )?;
    let shared = Arc::new(Shared {
        _reservation: shared_reservation,
        ..Default::default()
    });
    Ok((
        Tap {
            recording: PcmRecording::new(RecordedPcmDefinition::Pcm { format, options }),
            writer: Sink::Reader(writer),
            format,
            shared: Arc::clone(&shared),
            next_sample: None,
            reset: false,
            source_frames: 0,
            _reservation: reservation,
        },
        AudioPcmSubscription { reader, shared, format },
    ))
}

pub fn validate_format(format: AudioPcmFormat) -> Result<(), AudioError> {
    if format.channels == 0 || format.channels > 64 || format.sample_rate == 0 {
        return Err(AudioError::InvalidParameter {
            name: "format",
            reason: "must have 1..=64 channels and a nonzero sample rate",
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/pcm.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/pcm_memory.rs"]
mod memory_tests;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

#[cfg(all(test, feature = "wav"))]
#[path = "tests/wait.rs"]
mod wait;
