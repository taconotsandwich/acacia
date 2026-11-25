//! Capturing a bus to a WAV file.
//!
//! A [`CaptureTap`] is a bus analyzer that copies every post-fader block
//! into a ring; a writer thread drains the ring into the file through hound
//! and closes the file when the game stops the capture or the tap is gone.
//! Real-time rendering never allocates or blocks: a full ring drops frames
//! and counts them. Manual rendering waits for the writer to free capacity.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::command_capture::{RecordedAnalyzerDefinition, analyzers::MixerAnalyzerRecording};
use acacia_audio_analysis::AudioAnalyzer;
use acacia_audio_capture_api::RecordedFileWrite;
use acacia_audio_core::AudioError;

#[cfg(feature = "test-support")]
pub mod manual;
#[cfg(not(feature = "test-support"))]
mod manual;
#[cfg(feature = "test-support")]
pub mod memory;
#[cfg(not(feature = "test-support"))]
mod memory;
#[cfg(feature = "test-support")]
pub mod replay;
#[cfg(not(feature = "test-support"))]
mod replay;
#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
mod snapshot;
#[cfg(feature = "test-support")]
pub mod wave;
#[cfg(not(feature = "test-support"))]
pub(crate) mod wave;
pub(crate) use replay::ReplayCapture;

/// How long the writer sleeps when the ring is empty.
const WRITER_NAP: Duration = Duration::from_millis(5);

/// The sample format of a captured file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AudioCaptureFormat {
    /// 16-bit PCM, which every player reads; the mix clips at full scale.
    #[default]
    Int16,
    /// 32-bit float, the mix as rendered.
    Float32,
}

/// How to capture a bus.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AudioCaptureOptions {
    pub format: AudioCaptureFormat,
    /// How much audio the ring holds before frames drop. The writer thread
    /// drains it every few milliseconds, so this only has to cover a stall
    /// of the disk.
    pub buffer_ms: u32,
}

impl Default for AudioCaptureOptions {
    fn default() -> Self {
        Self {
            format: AudioCaptureFormat::Int16,
            buffer_ms: 1000,
        }
    }
}

/// Where a capture stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioCaptureStatus {
    /// Frames written to the file.
    pub frames: u64,
    /// Frames the ring had no room for.
    pub dropped_frames: u64,
    /// New blocks are omitted while the file stays open. Pauses do not insert silence.
    pub paused: bool,
    /// Whether the file is closed.
    pub finished: bool,
    /// The error that ended the writing early, if one did.
    pub error: Option<String>,
}

/// What the tap, the writer thread and the game all see.
#[derive(Debug, Default)]
pub struct CaptureShared {
    frames: AtomicU64,
    dropped_frames: AtomicU64,
    paused: AtomicBool,
    stop: AtomicBool,
    finished: AtomicBool,
    error: Mutex<Option<String>>,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl CaptureShared {
    fn status(&self) -> AudioCaptureStatus {
        let finished = self.finished.load(Ordering::Acquire);
        AudioCaptureStatus {
            frames: self.frames.load(Ordering::Acquire),
            dropped_frames: self.dropped_frames.load(Ordering::Relaxed),
            paused: self.paused.load(Ordering::Acquire) && !finished,
            finished,
            error: self
                .error
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
        }
    }
}

/// The analyzer that copies the bus into the ring.
pub struct CaptureTap {
    recording: MixerAnalyzerRecording,
    producer: rtrb::Producer<f32>,
    channels: usize,
    sample_rate: u32,
    #[cfg(feature = "test-support")]
    pub shared: Arc<CaptureShared>,
    #[cfg(not(feature = "test-support"))]
    shared: Arc<CaptureShared>,
    manual: Option<manual::WriterWait>,
    _ring_reservation: Option<Arc<acacia_audio_core::memory::MemoryReservation>>,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl AudioAnalyzer for CaptureTap {
    fn analyze(&mut self, samples: &[f32], channels: usize, sample_rate: u32, start_sample: u64) {
        self.recording
            .observe(samples.len(), channels, sample_rate, start_sample, false);
        let frames = samples.len() / channels.max(1);
        self.recording.file_write(|expected| {
            let mut write = expected.unwrap_or(RecordedFileWrite {
                frames,
                accepted: 0,
                stopped: self.shared.stop.load(Ordering::Acquire),
                finished: self.shared.finished.load(Ordering::Acquire),
                paused: self.shared.paused.load(Ordering::Acquire),
            });
            write.frames = frames;
            write.accepted = 0;
            if expected.is_some() {
                write.stopped |= self.shared.stop.load(Ordering::Acquire);
                write.finished |= self.shared.finished.load(Ordering::Acquire);
                self.shared.stop.store(write.stopped, Ordering::Release);
                self.shared
                    .finished
                    .store(write.finished, Ordering::Release);
                self.shared.paused.store(write.paused, Ordering::Release);
            }
            if write.stopped || write.finished || write.paused {
                return write;
            }
            if channels == self.channels && sample_rate == self.sample_rate {
                let target = expected.map_or(frames, |expected| expected.accepted.min(frames));
                let samples = &samples[..target * channels];
                write.accepted =
                    if let Some(wait) = self.manual.as_ref().filter(|wait| wait.active()) {
                        wait.push(&mut self.producer, &self.shared, samples, channels)
                    } else {
                        let room = target.min(self.producer.slots() / channels);
                        let (_, remainder) = self
                            .producer
                            .push_partial_slice(&samples[..room * channels]);
                        debug_assert!(remainder.is_empty());
                        room
                    };
            }
            if write.accepted < frames {
                self.shared
                    .dropped_frames
                    .fetch_add((frames - write.accepted) as u64, Ordering::Relaxed);
            }
            write
        });
    }

    /// The file keeps what it has; a reset of the graph is not a cut.
    fn reset(&mut self) {}

    fn finish(&self) {
        self.shared.stop.store(true, Ordering::Release);
    }

    fn name(&self) -> &'static str {
        "capture"
    }
    fn recording(&self) -> Option<&dyn acacia_audio_capture_api::AnalyzerRecordingState> {
        Some(&self.recording)
    }
    fn recording_mut(
        &mut self,
    ) -> Option<&mut dyn acacia_audio_capture_api::AnalyzerRecordingState> {
        Some(&mut self.recording)
    }
    fn snapshot_size(&self) -> Result<usize, acacia_audio_effects::DspSnapshotError> {
        self.saved_size()
    }
    fn write_snapshot(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, acacia_audio_effects::DspSnapshotError> {
        self.write_saved(output)
    }
    fn restore_snapshot(
        &mut self,
        input: &[u8],
    ) -> Result<(), acacia_audio_effects::DspSnapshotError> {
        self.restore_saved(input)
    }
}

/// The game's end of a capture: the writer thread and what it reports.
#[derive(Debug)]
pub struct CaptureHandle {
    shared: Arc<CaptureShared>,
    writer: Option<JoinHandle<()>>,
}

impl CaptureHandle {
    pub fn set_paused(&self, paused: bool) -> Result<(), AudioError> {
        if self.shared.stop.load(Ordering::Acquire) || self.shared.finished.load(Ordering::Acquire)
        {
            return Err(AudioError::InvalidParameter {
                name: "capture",
                reason: "capture has ended",
            });
        }
        self.shared.paused.store(paused, Ordering::Release);
        Ok(())
    }
    pub fn status(&self) -> AudioCaptureStatus {
        self.shared.status()
    }

    /// Close the file: the writer takes what the ring holds and writes the
    /// header, and this returns once it has.
    pub fn finish(mut self) -> AudioCaptureStatus {
        self.stop();
        self.shared.status()
    }

    fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

impl Drop for CaptureHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Create the file at `path` for `layout` at `sample_rate`, start its
/// writer, and return the tap to install on the bus with the game's handle.
pub fn start(
    path: &Path,
    layout: &acacia_audio_core::SpeakerLayout,
    clock: Arc<acacia_audio_clock::DspClock>,
    options: &AudioCaptureOptions,
    memory: Option<&acacia_audio_core::AudioMemory>,
) -> Result<(CaptureTap, CaptureHandle), AudioError> {
    let sample_rate = clock.sample_rate();
    validate(options, sample_rate)?;
    wave::byte_rate(layout, sample_rate, options.format)?;
    let capacity = usize::try_from(u64::from(options.buffer_ms) * u64::from(sample_rate) / 1000)
        .map_err(|_| storage_error())?;
    let samples = capacity
        .max(1)
        .checked_mul(layout.channels())
        .ok_or_else(storage_error)?;
    let mut worker_reservation = memory::writer(memory, samples, layout.channels())?;
    let (mut tap, consumer) = pair(layout, sample_rate, options, capacity, memory)?;
    let (writer, order) = wave::create(
        path,
        layout,
        sample_rate,
        options.format,
        worker_reservation
            .as_mut()
            .map(|reservation| reservation.split(wave::BUFFER_BYTES as u64)),
    )?;
    let buffers = memory::WriterBuffers {
        samples: vec![0.0; samples],
        order,
        _reservation: worker_reservation,
    };
    let shared = Arc::clone(&tap.shared);
    let format = options.format;
    let thread_shared = Arc::clone(&shared);
    let (progress, ready) = std::sync::mpsc::sync_channel(1);
    let writer = std::thread::Builder::new()
        .name("acacia-audio-capture".into())
        .spawn(move || write_all(writer, consumer, &thread_shared, format, buffers, progress))?;
    tap.manual = Some(manual::WriterWait::new(
        clock,
        writer.thread().clone(),
        ready,
    ));
    Ok((
        tap,
        CaptureHandle {
            shared,
            writer: Some(writer),
        },
    ))
}
test_access! {

fn pair(
    layout: &acacia_audio_core::SpeakerLayout,
    sample_rate: u32,
    options: &AudioCaptureOptions,
    capacity: usize,
    memory: Option<&acacia_audio_core::AudioMemory>,
) -> Result<(CaptureTap, memory::Consumer), AudioError> {
    validate(options, sample_rate)?;
    let channels = layout.channels();
    let samples = capacity
        .max(1)
        .checked_mul(channels)
        .filter(|samples| *samples <= isize::MAX as usize / size_of::<f32>())
        .ok_or_else(storage_error)?;
    let reservations = memory::Pair::new(memory, samples)?;
    let (producer, consumer) = rtrb::RingBuffer::new(samples);
    Ok((
        CaptureTap {
            recording: MixerAnalyzerRecording::new(RecordedAnalyzerDefinition::FileCapture {
                layout: layout.clone(),
                sample_rate,
                options: options.clone(),
            }),
            producer,
            channels,
            sample_rate,
            shared: Arc::new(CaptureShared {
                _reservation: reservations.shared,
                ..Default::default()
            }),
            manual: None,
            _ring_reservation: reservations.ring.clone(),
            _reservation: reservations.tap,
        },
        memory::Consumer {
            inner: consumer,
            _reservation: reservations.ring,
        },
    ))
}
}
test_access! {

pub(crate) fn validate(options: &AudioCaptureOptions, sample_rate: u32) -> Result<(), AudioError> {
    if options.buffer_ms == 0 {
        return Err(AudioError::InvalidParameter {
            name: "buffer_ms",
            reason: "must be longer than zero",
        });
    }
    if sample_rate == 0 {
        return Err(AudioError::InvalidParameter {
            name: "sample_rate",
            reason: "must be positive",
        });
    }
    Ok(())
}
}

test_access! {

fn storage_error() -> AudioError {
    AudioError::InvalidParameter {
        name: "buffer_ms",
        reason: "capture storage size overflow",
    }
}
}
test_access! {


fn wav_error(error: hound::Error) -> AudioError {
    match error {
        hound::Error::IoError(error) => AudioError::Io(error),
        other => AudioError::UnsupportedFormat(other.to_string()),
    }
}
}

/// The writer thread: drain the ring into the file until told to stop or
/// the tap is gone, then write the header.
fn write_all(
    mut writer: wave::Writer,
    mut consumer: memory::Consumer,
    shared: &CaptureShared,
    format: AudioCaptureFormat,
    mut buffers: memory::WriterBuffers,
    progress: std::sync::mpsc::SyncSender<()>,
) {
    let channels = buffers.order.len();
    let mut frames = 0_u64;
    let written = loop {
        let stopping = shared.stop.load(Ordering::Acquire);
        let samples = consumer.slots() / channels * channels;
        if samples == 0 {
            if stopping || consumer.is_abandoned() {
                break Ok(());
            }
            std::thread::park_timeout(WRITER_NAP);
            continue;
        }
        let (popped, _) = consumer.pop_partial_slice(&mut buffers.samples[..samples]);
        let _ = progress.try_send(());
        if let Err(error) = write_samples(&mut writer, popped, format, &buffers.order) {
            break Err(error);
        }
        frames += (samples / channels) as u64;
        shared.frames.store(frames, Ordering::Release);
    };
    if let Err(error) = written.and(writer.finalize()) {
        *shared.error.lock().unwrap_or_else(PoisonError::into_inner) = Some(error.to_string());
    }
    shared.finished.store(true, Ordering::Release);
}
test_access! {

pub(crate) fn write_samples(
    writer: &mut wave::Writer,
    samples: &[f32],
    format: AudioCaptureFormat,
    order: &[usize],
) -> hound::Result<()> {
    let mut samples = samples
        .chunks_exact(order.len())
        .flat_map(|frame| order.iter().map(move |index| frame[*index]));
    match format {
        AudioCaptureFormat::Float32 => samples.try_for_each(|sample| writer.write_sample(sample)),
        AudioCaptureFormat::Int16 => samples.try_for_each(|sample| {
            let scaled = (sample * 32_768.0).round().clamp(-32_768.0, 32_767.0);
            writer.write_sample(scaled as i16)
        }),
    }
}
}
