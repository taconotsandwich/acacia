use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::{AudioPcmFormat, Shared, Sink, Tap};
use crate::{AudioClip, AudioError, AudioPcmRead};

/// A finite recording budget, allocated before capture starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioRecordingOptions {
    pub max_frames: u32,
}

impl Default for AudioRecordingOptions {
    fn default() -> Self {
        Self {
            max_frames: 2_880_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

#[derive(Default)]
struct Progress {
    paused: AtomicBool,
    limit_reached: AtomicBool,
    dropped_frames: AtomicU64,
    discontinuities: AtomicU64,
}

/// An independent bounded take. Capture needs no game-frame pumping and no
/// worker thread. Dropping it discards the take without stopping its source.
pub struct AudioRecording {
    consumer: rtrb::Consumer<f32>,
    format: AudioPcmFormat,
    layout: crate::SpeakerLayout,
    shared: Arc<Shared>,
    progress: Arc<Progress>,
}

pub struct AudioRecordedClip {
    pub clip: AudioClip,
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
            max_frames: (self.consumer.buffer().capacity() / channels) as u64,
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
        let mut samples = vec![0.0; status.frames as usize * usize::from(self.format.channels)];
        let (_, rest) = self.consumer.pop_partial_slice(&mut samples);
        debug_assert!(rest.is_empty());
        AudioRecordedClip {
            clip: AudioClip::buffered(
                samples.into(),
                self.format.sample_rate,
                self.format.channels,
                status.frames,
                status.frames as f64 / f64::from(self.format.sample_rate),
            )
            .with_speaker_layout(self.layout.clone())
            .expect("validated recording layout"),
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
}

impl Writer {
    pub(super) fn write(&mut self, samples: &[f32], timestamp: AudioPcmRead) {
        if self.progress.paused.load(Ordering::Acquire) {
            self.next_frame = None;
            return;
        }
        let gap = self
            .next_frame
            .map_or(0, |next| timestamp.source_frame.saturating_sub(next));
        if timestamp.discontinuous || gap != 0 || timestamp.dropped_frames != 0 {
            self.progress
                .discontinuities
                .fetch_add(1, Ordering::Relaxed);
        }
        self.progress
            .dropped_frames
            .fetch_add(gap.max(timestamp.dropped_frames), Ordering::Relaxed);
        let count = samples.len().min(self.producer.slots()) / self.channels * self.channels;
        let (_, rest) = self.producer.push_partial_slice(&samples[..count]);
        debug_assert!(rest.is_empty());
        self.next_frame = Some(
            timestamp
                .source_frame
                .saturating_add((samples.len() / self.channels) as u64),
        );
        if self.producer.slots() < self.channels {
            self.progress.limit_reached.store(true, Ordering::Release);
            self.shared.finish();
        }
    }
}

pub(crate) fn start(
    format: AudioPcmFormat,
    options: AudioRecordingOptions,
    layout: Option<crate::SpeakerLayout>,
) -> Result<(Tap, AudioRecording), AudioError> {
    super::validate_format(format)?;
    let layout = layout.map_or_else(|| crate::SpeakerLayout::for_channels(format.channels), Ok)?;
    if layout.channels() != usize::from(format.channels) {
        return Err(crate::channels::invalid(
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
    let (producer, consumer) = rtrb::RingBuffer::new(samples as usize);
    let shared = Arc::new(Shared::default());
    let progress = Arc::new(Progress::default());
    let writer = Writer {
        producer,
        channels: usize::from(format.channels),
        shared: shared.clone(),
        progress: progress.clone(),
        next_frame: None,
    };
    Ok((
        Tap {
            recording: None,
            writer: Sink::Recording(writer),
            format,
            shared: shared.clone(),
            next_sample: None,
            reset: false,
            source_frames: 0,
        },
        AudioRecording {
            consumer,
            format,
            layout,
            shared,
            progress,
        },
    ))
}

#[cfg(test)]
#[path = "../tests/recording.rs"]
mod tests;
