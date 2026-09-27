//! Capturing a bus to a WAV file.
//!
//! A [`CaptureTap`] is a bus analyzer that copies every post-fader block
//! into a ring; a writer thread drains the ring into the file through hound
//! and closes the file when the game stops the capture or the tap is gone.
//! The callback never allocates or blocks: a full ring drops frames and
//! counts them.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use super::analysis::AudioAnalyzer;
use crate::AudioError;

/// How long the writer sleeps when the ring is empty.
const WRITER_NAP: Duration = Duration::from_millis(5);

/// The sample format of a captured file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AudioCaptureFormat {
    /// 16-bit PCM, which every player reads; the mix clips at full scale.
    #[default]
    Int16,
    /// 32-bit float, the mix as rendered.
    Float32,
}

/// How to capture a bus.
#[derive(Debug, Clone, PartialEq, Eq)]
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
struct CaptureShared {
    frames: AtomicU64,
    dropped_frames: AtomicU64,
    paused: AtomicBool,
    stop: AtomicBool,
    finished: AtomicBool,
    error: Mutex<Option<String>>,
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
pub(crate) struct CaptureTap {
    producer: rtrb::Producer<f32>,
    channels: usize,
    sample_rate: u32,
    shared: Arc<CaptureShared>,
}

impl AudioAnalyzer for CaptureTap {
    fn analyze(&mut self, samples: &[f32], channels: usize, sample_rate: u32, _start_sample: u64) {
        if self.shared.stop.load(Ordering::Acquire)
            || self.shared.finished.load(Ordering::Acquire)
            || self.shared.paused.load(Ordering::Acquire)
        {
            return;
        }
        let frames = samples.len() / channels.max(1);
        let mut pushed = 0;
        if channels == self.channels && sample_rate == self.sample_rate {
            pushed = frames.min(self.producer.slots() / channels);
            let (_, remainder) = self
                .producer
                .push_partial_slice(&samples[..pushed * channels]);
            debug_assert!(remainder.is_empty());
        }
        if pushed < frames {
            self.shared
                .dropped_frames
                .fetch_add((frames - pushed) as u64, Ordering::Relaxed);
        }
    }

    /// The file keeps what it has; a reset of the graph is not a cut.
    fn reset(&mut self) {}

    fn finish(&self) {
        self.shared.stop.store(true, Ordering::Release);
    }

    fn name(&self) -> &'static str {
        "capture"
    }
}

/// The game's end of a capture: the writer thread and what it reports.
#[derive(Debug)]
pub(crate) struct CaptureHandle {
    shared: Arc<CaptureShared>,
    writer: Option<JoinHandle<()>>,
}

impl CaptureHandle {
    pub(crate) fn set_paused(&self, paused: bool) -> Result<(), AudioError> {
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
    pub(crate) fn status(&self) -> AudioCaptureStatus {
        self.shared.status()
    }

    /// Close the file: the writer takes what the ring holds and writes the
    /// header, and this returns once it has.
    pub(crate) fn finish(mut self) -> AudioCaptureStatus {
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

/// Create the file at `path` for `channels` at `sample_rate`, start its
/// writer, and return the tap to install on the bus with the game's handle.
pub(crate) fn start(
    path: &Path,
    channels: u16,
    sample_rate: u32,
    options: &AudioCaptureOptions,
) -> Result<(CaptureTap, CaptureHandle), AudioError> {
    if options.buffer_ms == 0 {
        return Err(AudioError::InvalidParameter {
            name: "buffer_ms",
            reason: "must be longer than zero",
        });
    }
    let (bits_per_sample, sample_format) = match options.format {
        AudioCaptureFormat::Int16 => (16, hound::SampleFormat::Int),
        AudioCaptureFormat::Float32 => (32, hound::SampleFormat::Float),
    };
    let spec = hound::WavSpec {
        channels,
        sample_rate,
        bits_per_sample,
        sample_format,
    };
    let writer = hound::WavWriter::create(path, spec).map_err(wav_error)?;
    let channels = usize::from(channels.max(1));
    let capacity_frames =
        (u64::from(options.buffer_ms) * u64::from(sample_rate) / 1000).max(1) as usize;
    let (producer, consumer) = rtrb::RingBuffer::new(capacity_frames * channels);
    let shared = Arc::new(CaptureShared::default());
    let tap = CaptureTap {
        producer,
        channels,
        sample_rate,
        shared: Arc::clone(&shared),
    };
    let format = options.format;
    let thread_shared = Arc::clone(&shared);
    let writer = std::thread::Builder::new()
        .name("acacia-audio-capture".into())
        .spawn(move || write_all(writer, consumer, &thread_shared, format, channels))?;
    Ok((
        tap,
        CaptureHandle {
            shared,
            writer: Some(writer),
        },
    ))
}

fn wav_error(error: hound::Error) -> AudioError {
    match error {
        hound::Error::IoError(error) => AudioError::Io(error),
        other => AudioError::UnsupportedFormat(other.to_string()),
    }
}

/// The writer thread: drain the ring into the file until told to stop or
/// the tap is gone, then write the header.
fn write_all(
    mut writer: hound::WavWriter<BufWriter<File>>,
    mut consumer: rtrb::Consumer<f32>,
    shared: &CaptureShared,
    format: AudioCaptureFormat,
    channels: usize,
) {
    let mut scratch = vec![0.0_f32; consumer.buffer().capacity()];
    let mut frames = 0_u64;
    let written = loop {
        let stopping = shared.stop.load(Ordering::Acquire);
        let samples = consumer.slots() / channels * channels;
        if samples == 0 {
            if stopping || consumer.is_abandoned() {
                break Ok(());
            }
            std::thread::sleep(WRITER_NAP);
            continue;
        }
        let (popped, _) = consumer.pop_partial_slice(&mut scratch[..samples]);
        if let Err(error) = write_samples(&mut writer, popped, format) {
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

fn write_samples(
    writer: &mut hound::WavWriter<BufWriter<File>>,
    samples: &[f32],
    format: AudioCaptureFormat,
) -> hound::Result<()> {
    match format {
        AudioCaptureFormat::Float32 => samples
            .iter()
            .try_for_each(|&sample| writer.write_sample(sample)),
        AudioCaptureFormat::Int16 => samples.iter().try_for_each(|&sample| {
            let scaled = (sample * 32_768.0).round().clamp(-32_768.0, 32_767.0);
            writer.write_sample(scaled as i16)
        }),
    }
}
