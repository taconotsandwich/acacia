use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::input::ring::{CaptureReader, CaptureWriter, pcm_ring};
use crate::mixer::analysis::AudioAnalyzer;
use crate::{AudioError, AudioPcmRead, AudioTimestampSource, DspClock};

pub(crate) const MAX_SUBSCRIPTIONS: usize = 8;
#[cfg(feature = "wav")]
pub(crate) mod file_recording;
pub(crate) mod input;
pub(crate) mod push;
pub(crate) mod recording;
mod snapshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AudioPcmOptions {
    pub capacity_frames: u32,
}

impl Default for AudioPcmOptions {
    fn default() -> Self {
        Self {
            capacity_frames: 4096,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AudioPcmFormat {
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioPcmStatus {
    pub available_frames: usize,
    pub dropped_frames: u64,
    /// The source ended or this reader was stopped. Queued frames remain readable.
    pub finished: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Shared {
    closed: AtomicBool,
    finished: AtomicBool,
    _reservation: Option<crate::memory::MemoryReservation>,
}

impl Shared {
    pub(crate) fn closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
    pub(crate) fn finished(&self) -> bool {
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
    reader: CaptureReader,
    shared: Arc<Shared>,
}

impl AudioPcmSubscription {
    pub fn format(&self) -> AudioPcmFormat {
        self.format
    }

    pub fn status(&self) -> AudioPcmStatus {
        AudioPcmStatus {
            available_frames: self.reader.available_frames(),
            dropped_frames: self.reader.diagnostics().overflow_frames,
            finished: self.shared.closed() || self.shared.finished(),
        }
    }

    pub fn read(&mut self, output: &mut [f32]) -> Result<AudioPcmRead, AudioError> {
        if !output
            .len()
            .is_multiple_of(usize::from(self.format.channels))
        {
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
    Reader(CaptureWriter),
    Recording(recording::Writer),
}

pub(crate) struct Tap {
    recording: crate::command_capture::AnalyzerRecording,
    writer: Sink,
    format: AudioPcmFormat,
    shared: Arc<Shared>,
    next_sample: Option<u64>,
    reset: bool,
    source_frames: u64,
    _reservation: Option<crate::memory::MemoryReservation>,
}

impl Tap {
    pub(crate) fn shared(&self) -> Arc<Shared> {
        Arc::clone(&self.shared)
    }
    pub(crate) fn write_stamped(&mut self, samples: &[f32], timestamp: AudioPcmRead) {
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
            Sink::Reader(writer) => {
                writer.write_stamped_observed(samples, timestamp, |frames, accepted| {
                    self.recording.pcm_write(frames, accepted)
                })
            }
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
        let discontinuous = std::mem::take(&mut self.reset)
            || self.next_sample.is_some_and(|next| next != start_sample);
        self.write_open(
            samples,
            AudioPcmRead {
                source_frame: self.source_frames,
                dsp_sample: start_sample,
                dsp_sample_rate: sample_rate,
                host_time_nanos: (u128::from(start_sample) * 1_000_000_000
                    / u128::from(sample_rate))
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
    fn recording(&self) -> Option<&crate::command_capture::AnalyzerRecording> {
        Some(&self.recording)
    }
    fn recording_mut(&mut self) -> Option<&mut crate::command_capture::AnalyzerRecording> {
        Some(&mut self.recording)
    }
    fn snapshot_size(&self) -> Result<usize, crate::DspSnapshotError> {
        self.saved_size()
    }
    fn write_snapshot(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, crate::DspSnapshotError> {
        self.write_saved(output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), crate::DspSnapshotError> {
        self.restore_saved(input)
    }
}

impl AudioPcmOptions {
    pub(crate) fn validate(self, format: AudioPcmFormat) -> Result<(), AudioError> {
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

pub(crate) fn subscribe(
    format: AudioPcmFormat,
    clock: Arc<DspClock>,
    options: AudioPcmOptions,
    memory: Option<&crate::AudioMemory>,
) -> Result<(Tap, AudioPcmSubscription), AudioError> {
    subscribe_with_capacity(
        format,
        clock,
        options,
        (
            options.capacity_frames as usize,
            options.capacity_frames as usize,
        ),
        memory,
    )
}

pub(crate) fn subscribe_with_capacity(
    format: AudioPcmFormat,
    clock: Arc<DspClock>,
    options: AudioPcmOptions,
    capacity: (usize, usize),
    memory: Option<&crate::AudioMemory>,
) -> Result<(Tap, AudioPcmSubscription), AudioError> {
    options.validate(format)?;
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
                crate::AudioMemoryCategory::Analysis,
                (size_of::<Tap>() + size_of::<Shared>()) as u64,
            )
        })
        .transpose()?;
    let shared_reservation = reservation
        .as_mut()
        .map(|reservation| reservation.split(size_of::<Shared>() as u64));
    let (writer, reader) = pcm_ring(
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
            recording: crate::command_capture::AnalyzerRecording::new(
                crate::command_capture::RecordedAnalyzerDefinition::Pcm { format, options },
            ),
            writer: Sink::Reader(writer),
            format,
            shared: Arc::clone(&shared),
            next_sample: None,
            reset: false,
            source_frames: 0,
            _reservation: reservation,
        },
        AudioPcmSubscription {
            reader,
            shared,
            format,
        },
    ))
}

pub(crate) fn validate_format(format: AudioPcmFormat) -> Result<(), AudioError> {
    if format.channels == 0 || format.channels > 64 || format.sample_rate == 0 {
        return Err(AudioError::InvalidParameter {
            name: "format",
            reason: "must have 1..=64 channels and a nonzero sample rate",
        });
    }
    Ok(())
}

#[cfg(feature = "ffi")]
#[derive(Default)]
pub(crate) struct ManagedSubscriptions {
    pub(crate) streams: std::collections::BTreeMap<u64, std::sync::Mutex<push::AudioPcmStream>>,
    pub(crate) entries: std::collections::BTreeMap<u64, std::sync::Mutex<AudioPcmSubscription>>,
    pub(crate) recordings:
        std::collections::BTreeMap<u64, std::sync::Mutex<recording::AudioRecording>>,
    #[cfg(feature = "wav")]
    pub(crate) file_recordings:
        std::collections::BTreeMap<u64, std::sync::Mutex<file_recording::AudioFileRecording>>,
}
#[cfg(feature = "ffi")]
impl acacia_ecs::Resource for ManagedSubscriptions {}

#[cfg(feature = "ffi")]
impl ManagedSubscriptions {
    pub(crate) fn insert_stream(&mut self, stream: push::AudioPcmStream) -> u64 {
        let id = Self::next_id();
        self.streams.insert(id, std::sync::Mutex::new(stream));
        id
    }
    pub(crate) fn insert(&mut self, subscription: AudioPcmSubscription) -> u64 {
        let id = Self::next_id();
        self.entries.insert(id, std::sync::Mutex::new(subscription));
        id
    }
    pub(crate) fn insert_recording(&mut self, recording: recording::AudioRecording) -> u64 {
        let id = Self::next_id();
        self.recordings.insert(id, std::sync::Mutex::new(recording));
        id
    }
    #[cfg(feature = "wav")]
    pub(crate) fn insert_file_recording(
        &mut self,
        recording: file_recording::AudioFileRecording,
    ) -> u64 {
        let id = Self::next_id();
        self.file_recordings
            .insert(id, std::sync::Mutex::new(recording));
        id
    }
    fn next_id() -> u64 {
        use std::sync::atomic::AtomicU64;
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .expect("PCM subscription id space exhausted")
    }
}

#[cfg(test)]
#[path = "tests/pcm.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/pcm_memory.rs"]
mod memory_tests;
