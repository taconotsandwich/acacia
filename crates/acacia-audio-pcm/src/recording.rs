use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::{AudioPcmFormat, PcmRecording, RecordedPcmDefinition, Shared, Sink, Tap};

use crate::AudioPcmRead;
use acacia_audio_capture_api::RecordedClipWrite;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioError, RuntimeAudioClip};
#[cfg(feature = "test-support")]
pub mod memory;
#[cfg(not(feature = "test-support"))]
mod memory;
#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
mod snapshot;

pub(super) use snapshot::Checkpoint;

/// A finite recording budget, allocated before capture starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioRecordingOptions {
    pub max_frames: u32,
}

impl AudioRecordingOptions {
    /// Replaces [`Self::max_frames`].
    pub fn with_max_frames(mut self, max_frames: u32) -> Self {
        self.max_frames = max_frames;
        self
    }
}

impl Default for AudioRecordingOptions {
    fn default() -> Self {
        Self { max_frames: 2_880_000 }
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct AudioRecordingStatus {
    pub frames: u64,
    pub max_frames: u64,
    /// Missing source frames; pauses and reaching the budget are excluded.
    pub dropped_frames: u64,
    pub discontinuities: u64,
    pub paused: bool,
    pub finished: bool,
    pub limit_reached: bool,
}

impl AudioRecordingStatus {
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

    /// Replaces [`Self::discontinuities`].
    pub fn with_discontinuities(mut self, discontinuities: u64) -> Self {
        self.discontinuities = discontinuities;
        self
    }

    /// Replaces [`Self::paused`].
    pub fn with_paused(mut self, paused: bool) -> Self {
        self.paused = paused;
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
}
#[derive(Default)]
struct Progress {
    paused: AtomicBool,
    limit_reached: AtomicBool,
    dropped_frames: AtomicU64,
    discontinuities: AtomicU64,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

/// An independent bounded take. Capture needs no game-frame pumping and no
/// worker thread. Dropping it discards the take without stopping its source.
pub struct AudioRecording {
    output: Option<memory::Export>,
    consumer: rtrb::Consumer<f32>,
    format: AudioPcmFormat,
    layout: acacia_audio_core::AudioSpeakerLayout,
    shared: Arc<Shared>,
    progress: Arc<Progress>,
    max_frames: u32,
    _ring_reservation: Option<Arc<acacia_audio_core::memory::MemoryReservation>>,
}

#[non_exhaustive]
pub struct AudioRecordedClip {
    pub clip: RuntimeAudioClip,
    pub status: AudioRecordingStatus,
}

impl AudioRecording {
    pub fn format(&self) -> AudioPcmFormat {
        self.format
    }

    pub fn status(&self) -> AudioRecordingStatus {
        let channels = usize::from(self.format.channels);
        let finished = self.shared.closed() || self.shared.finished();
        AudioRecordingStatus {
            frames: (self.consumer.slots() / channels) as u64,
            max_frames: u64::from(self.max_frames),
            dropped_frames: self.progress.dropped_frames.load(Ordering::Acquire),
            discontinuities: self.progress.discontinuities.load(Ordering::Acquire),
            paused: !finished && self.progress.paused.load(Ordering::Acquire),
            finished,
            limit_reached: self.progress.limit_reached.load(Ordering::Acquire),
        }
    }

    /// Observed at the next block. Paused blocks leave no silence in the clip.
    pub fn set_paused(&self, paused: bool) -> Result<(), AudioError> {
        if self.shared.closed() || self.shared.finished() {
            return Err(AudioError::InvalidParameter {
                name: "recording",
                reason: "recording has ended",
            });
        }
        self.progress.paused.store(paused, Ordering::Release);
        Ok(())
    }

    pub fn stop(&self) {
        self.shared.closed.store(true, Ordering::Release);
    }

    /// Return frames committed at this call's boundary; an in-flight callback
    /// may be omitted. The clip owns its samples and outlives this source.
    pub fn finish(mut self) -> AudioRecordedClip {
        self.stop();
        let status = self.status();
        let count = status.frames as usize * usize::from(self.format.channels);
        let output = self.output.take();
        let mut build = |metadata| {
            let mut samples = vec![0.0; count];
            let (_, rest) = self.consumer.pop_partial_slice(&mut samples);
            debug_assert!(rest.is_empty());
            acacia_audio_core::engine::clip_with_metadata(
                metadata,
                acacia_audio_core::AudioClipLoadType::Buffer,
                acacia_audio_core::AudioClipData::Buffer(samples.into()),
                self.format.sample_rate,
                self.format.channels,
                status.frames,
                status.frames as f64 / f64::from(self.format.sample_rate),
            )
        };
        let clip = match output {
            Some(output) => output.finish(build),
            None => build(Arc::new(acacia_audio_core::AudioClipMetadata {
                speaker_layout: Some(self.layout.clone()),
                ..Default::default()
            })),
        };
        AudioRecordedClip {
            clip: clip.into_runtime(),
            status,
        }
    }
}

impl Drop for AudioRecording {
    fn drop(&mut self) {
        self.stop();
    }
}
pub(super) struct Writer {
    producer: rtrb::Producer<f32>,
    channels: usize,
    shared: Arc<Shared>,
    progress: Arc<Progress>,
    next_frame: Option<u64>,
    written_frames: u64,
    max_frames: u32,
    _ring_reservation: Option<Arc<acacia_audio_core::memory::MemoryReservation>>,
}

impl Writer {
    pub(super) fn write(
        &mut self,
        samples: &[f32],
        timestamp: AudioPcmRead,
        expected: Option<RecordedClipWrite>,
    ) -> RecordedClipWrite {
        let frames = samples.len() / self.channels;
        let paused = expected.map_or_else(
            || self.progress.paused.load(Ordering::Acquire),
            |expected| expected.paused,
        );
        if expected.is_some() {
            self.progress.paused.store(paused, Ordering::Release);
        }
        if paused {
            self.next_frame = None;
            return RecordedClipWrite {
                frames,
                accepted: 0,
                paused,
                limit_reached: false,
            };
        }
        let gap = self
            .next_frame
            .map_or(0, |next| timestamp.source_frame.saturating_sub(next));
        if timestamp.discontinuous || gap != 0 || timestamp.dropped_frames != 0 {
            self.progress.discontinuities.fetch_add(1, Ordering::Relaxed);
        }
        self.progress
            .dropped_frames
            .fetch_add(gap.max(timestamp.dropped_frames), Ordering::Relaxed);
        let remaining = u64::from(self.max_frames).saturating_sub(self.written_frames) as usize;
        let room = frames.min(self.producer.slots() / self.channels).min(remaining);
        let accepted = expected.map_or(room, |expected| expected.accepted.min(room));
        let count = accepted * self.channels;
        let (_, rest) = self.producer.push_partial_slice(&samples[..count]);
        debug_assert!(rest.is_empty());
        self.written_frames += accepted as u64;
        self.next_frame = Some(
            timestamp
                .source_frame
                .saturating_add((samples.len() / self.channels) as u64),
        );
        let limit_reached = self.written_frames == u64::from(self.max_frames);
        if limit_reached {
            self.progress.limit_reached.store(true, Ordering::Release);
            self.shared.finish();
        }
        RecordedClipWrite {
            frames,
            accepted,
            paused,
            limit_reached,
        }
    }
}
pub fn validate(
    format: AudioPcmFormat,
    options: AudioRecordingOptions,
    layout: &acacia_audio_core::AudioSpeakerLayout,
    capacity: usize,
) -> Result<usize, AudioError> {
    super::validate_format(format)?;
    if layout.channels() != usize::from(format.channels) {
        return Err(acacia_audio_core::channels::invalid(
            "recording layout must match its format",
        ));
    }
    let samples = u64::from(options.max_frames) * u64::from(format.channels);
    if options.max_frames == 0 || samples > 67_108_864 {
        return Err(AudioError::InvalidParameter {
            name: "max_frames",
            reason: "must be positive and fit a 256 MiB PCM buffer",
        });
    }
    let samples = capacity
        .max(1)
        .checked_mul(usize::from(format.channels))
        .filter(|samples| *samples <= isize::MAX as usize / size_of::<f32>())
        .ok_or(AudioError::InvalidParameter {
            name: "max_frames",
            reason: "recording storage size overflow",
        })?;
    Ok(samples)
}

pub fn start(
    format: AudioPcmFormat,
    options: AudioRecordingOptions,
    layout: Option<acacia_audio_core::AudioSpeakerLayout>,
    memory: Option<&acacia_audio_core::AudioMemory>,
) -> Result<(Tap, AudioRecording), AudioError> {
    start_with_capacity(format, options, layout, options.max_frames as usize, memory)
}
pub fn start_with_capacity(
    format: AudioPcmFormat,
    options: AudioRecordingOptions,
    layout: Option<acacia_audio_core::AudioSpeakerLayout>,
    capacity: usize,
    memory: Option<&acacia_audio_core::AudioMemory>,
) -> Result<(Tap, AudioRecording), AudioError> {
    super::validate_format(format)?;
    let layout = layout.map_or_else(
        || acacia_audio_core::AudioSpeakerLayout::for_channels(format.channels),
        Ok,
    )?;
    let samples = validate(format, options, &layout, capacity)?;
    let reservations = memory::Reservations::new(
        memory,
        samples,
        samples.min(options.max_frames as usize * usize::from(format.channels)),
        &layout,
    )?;
    let (producer, consumer) = rtrb::RingBuffer::new(samples);
    let shared = Arc::new(Shared {
        _reservation: reservations.shared,
        ..Default::default()
    });
    let progress = Arc::new(Progress {
        _reservation: reservations.progress,
        ..Default::default()
    });
    let writer = Writer {
        producer,
        channels: usize::from(format.channels),
        shared: shared.clone(),
        progress: progress.clone(),
        next_frame: None,
        written_frames: 0,
        max_frames: options.max_frames,
        _ring_reservation: reservations.ring.clone(),
    };
    Ok((
        Tap {
            recording: PcmRecording::new(RecordedPcmDefinition::Recording {
                format,
                options,
                layout: layout.clone(),
            }),
            writer: Sink::Recording(writer),
            format,
            shared: shared.clone(),
            next_sample: None,
            reset: false,
            source_frames: 0,
            _reservation: reservations.tap,
        },
        AudioRecording {
            output: reservations.output,
            consumer,
            format,
            layout,
            shared,
            progress,
            max_frames: options.max_frames,
            _ring_reservation: reservations.ring,
        },
    ))
}

#[cfg(test)]
#[path = "tests/recording.rs"]
mod tests;
