use acacia_audio_core::engine::ValidateAt;
use acacia_audio_core::memory::AudioMemoryInternal;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use crate::{
    AudioCaptureFormat, AudioPcmFormat, AudioPcmOptions, AudioPcmRead, Shared as PcmShared, Tap, subscribe,
    validate_format,
};
use acacia_audio_core::AudioError;

#[cfg(feature = "test-support")]
pub mod worker;
#[cfg(not(feature = "test-support"))]
mod worker;

/// A bounded queue and finite file budget. Files use RIFF WAVE, not RF64.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioFileRecordingOptions {
    pub format: AudioCaptureFormat,
    pub buffer_ms: u32,
    pub max_frames: u64,
}

impl AudioFileRecordingOptions {
    /// Replaces [`Self::format`].
    pub fn with_format(mut self, format: AudioCaptureFormat) -> Self {
        self.format = format;
        self
    }

    /// Replaces [`Self::buffer_ms`].
    pub fn with_buffer_ms(mut self, buffer_ms: u32) -> Self {
        self.buffer_ms = buffer_ms;
        self
    }

    /// Replaces [`Self::max_frames`].
    pub fn with_max_frames(mut self, max_frames: u64) -> Self {
        self.max_frames = max_frames;
        self
    }
}

impl Default for AudioFileRecordingOptions {
    fn default() -> Self {
        Self {
            format: AudioCaptureFormat::Float32,
            buffer_ms: 1000,
            max_frames: 2_880_000,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioFileRecordingStatus {
    pub frames: u64,
    pub max_frames: u64,
    /// Missing source frames before delivered spans, as recorded in the timeline.
    pub dropped_frames: u64,
    /// Queue overflow, including trailing losses with no subsequent span.
    /// This overlaps `dropped_frames`; do not add the two counters.
    /// At the frame limit it can include audio beyond the saved prefix; use
    /// the timeline's span gaps to assess that finite prefix.
    pub queue_dropped_frames: u64,
    pub discontinuities: u64,
    /// The worker has closed both files. Inspect `error` before using them.
    pub finished: bool,
    pub limit_reached: bool,
    pub error: Option<String>,
}

impl AudioFileRecordingStatus {
    /// Replaces [`Self::frames`].
    pub fn with_frames(mut self, frames: u64) -> Self {
        self.frames = frames;
        self
    }

    /// Replaces [`Self::max_frames`].
    pub fn with_max_frames(mut self, max_frames: u64) -> Self {
        self.max_frames = max_frames;
        self
    }

    /// Replaces [`Self::dropped_frames`].
    pub fn with_dropped_frames(mut self, dropped_frames: u64) -> Self {
        self.dropped_frames = dropped_frames;
        self
    }

    /// Replaces [`Self::queue_dropped_frames`].
    pub fn with_queue_dropped_frames(mut self, queue_dropped_frames: u64) -> Self {
        self.queue_dropped_frames = queue_dropped_frames;
        self
    }

    /// Replaces [`Self::discontinuities`].
    pub fn with_discontinuities(mut self, discontinuities: u64) -> Self {
        self.discontinuities = discontinuities;
        self
    }

    /// Replaces [`Self::finished`].
    pub fn with_finished(mut self, finished: bool) -> Self {
        self.finished = finished;
        self
    }

    /// Replaces [`Self::limit_reached`].
    pub fn with_limit_reached(mut self, limit_reached: bool) -> Self {
        self.limit_reached = limit_reached;
        self
    }

    /// Replaces [`Self::error`].
    pub fn with_error(mut self, error: impl Into<String>) -> Self {
        self.error = Some(error.into());
        self
    }
}

/// One JSON line in the timing sidecar. Frame offsets refer to the saved WAV;
/// source, host and DSP timestamps retain the input subscription's semantics.
/// Missing frames are omitted, never filled or silently treated as continuous.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
#[non_exhaustive]
pub enum AudioFileRecordingEvent {
    Header { format: AudioPcmFormat, max_frames: u64 },
    Frames { file_frame: u64, read: AudioPcmRead },
    Finished { status: AudioFileRecordingStatus },
}

impl AudioFileRecordingEvent {
    /// Parse one complete JSON line. A line a crash cut short is not a saved
    /// span and is refused.
    pub fn parse(line: &str) -> Result<Self, AudioError> {
        serde_json::from_str(line).map_err(|error| AudioError::Decode(error.to_string()))
    }
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    status: Mutex<AudioFileRecordingStatus>,
    #[cfg(test)]
    finished: std::sync::Condvar,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

/// An independent input recording. No file IO, allocation or waiting occurs in
/// the capture callback. Both paths must be new; existing files are preserved.
/// The WAV header and timing journal are checkpointed once per second.
/// `stop` and drop request asynchronous finalization; `finish` waits for it.
pub struct AudioFileRecording {
    format: AudioPcmFormat,
    source: Arc<PcmShared>,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl AudioFileRecording {
    /// `take.wav` is paired with `take.wav.timing.jsonl`.
    pub fn timing_path(path: impl AsRef<Path>) -> PathBuf {
        let mut path = path.as_ref().as_os_str().to_owned();
        path.push(".timing.jsonl");
        path.into()
    }

    pub fn format(&self) -> AudioPcmFormat {
        self.format
    }

    pub fn status(&self) -> AudioFileRecordingStatus {
        self.shared
            .status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Preserve the committed queue prefix; a capture callback already in
    /// flight may be omitted. The worker drains that prefix before closing.
    pub fn stop(&self) {
        self.source.closed.store(true, Ordering::Release);
        self.shared.stop.store(true, Ordering::Release);
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }

    /// Wait for disk IO and finalization. Call on a worker if the caller cannot block.
    pub fn finish(mut self) -> AudioFileRecordingStatus {
        self.stop();
        if self.worker.take().is_some_and(|worker| worker.join().is_err()) {
            let mut status = self.shared.status.lock().unwrap_or_else(PoisonError::into_inner);
            status.finished = true;
            status.error = Some("file recording worker panicked".into());
            #[cfg(test)]
            self.shared.finished.notify_all();
        }
        self.status()
    }
}

impl Drop for AudioFileRecording {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn start(
    path: &Path,
    format: AudioPcmFormat,
    clock: Arc<acacia_audio_clock::DspClock>,
    options: AudioFileRecordingOptions,
    memory: Option<&acacia_audio_core::AudioMemory>,
) -> Result<(Tap, AudioFileRecording), AudioError> {
    if cfg!(target_arch = "wasm32") {
        return Err(invalid(
            "file recording requires a native filesystem and worker threads",
        ));
    }
    validate_format(format)?;
    let bytes = match options.format {
        AudioCaptureFormat::Int16 => 2,
        AudioCaptureFormat::Float32 => 4,
    } * u64::from(format.channels);
    if options.max_frames == 0 || options.max_frames > (u64::from(u32::MAX) - 60) / bytes {
        return Err(invalid("max_frames must be positive and fit a RIFF WAVE file"));
    }
    if !(1..=10_000).contains(&options.buffer_ms) {
        return Err(invalid("buffer_ms must be in 1..=10000"));
    }
    let capacity_frames = (u64::from(options.buffer_ms) * u64::from(format.sample_rate) / 1000)
        .max(1)
        .min(options.max_frames);
    let pcm_options = AudioPcmOptions {
        capacity_frames: u32::try_from(capacity_frames).map_err(|_| invalid("queue is too large"))?,
    };
    pcm_options.validate_at(format)?;
    let (tap, subscription) = subscribe(format, clock, pcm_options, memory)?;
    let shared = Arc::new(Shared {
        status: Mutex::new(AudioFileRecordingStatus {
            max_frames: options.max_frames,
            ..Default::default()
        }),
        _reservation: memory
            .map(|memory| {
                memory.reserve(
                    acacia_audio_core::AudioMemoryCategory::Recording,
                    size_of::<Shared>() as u64,
                )
            })
            .transpose()?,
        ..Default::default()
    });
    let prepared = worker::Prepared::new(path, format, options, memory)?;
    let source = Arc::clone(&subscription.shared);
    let thread_shared = Arc::clone(&shared);
    let worker = std::thread::Builder::new()
        .name("acacia-input-recording".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                prepared.run(subscription, options, &thread_shared);
            }));
            if result.is_err() {
                let mut status = thread_shared.status.lock().unwrap_or_else(PoisonError::into_inner);
                status.finished = true;
                status.error = Some("file recording worker panicked".into());
                #[cfg(test)]
                thread_shared.finished.notify_all();
            }
        })?;
    Ok((
        tap,
        AudioFileRecording {
            format,
            source,
            shared,
            worker: Some(worker),
        },
    ))
}
fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "file_recording",
        reason,
    }
}

#[cfg(test)]
#[path = "tests/file_recording.rs"]
mod tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/pcm/file_recording/crash.rs"]
mod crash_tests;
