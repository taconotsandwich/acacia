use super::*;

use crate::voice::monitor::delivery::DeliveryQueue;

#[derive(Default)]
pub(super) struct PlaybackCursor {
    sequence: AtomicU64,
    generation: AtomicU64,
    frames: AtomicU64,
}

impl PlaybackCursor {
    fn publish(&self, generation: u64, frames: u64) {
        // Exactly one writer: the device consumer. A direct MixerEngine uses
        // the render cursor instead. Readers never wait for either writer.
        self.sequence.fetch_add(1, Ordering::AcqRel);
        self.generation.store(generation, Ordering::Relaxed);
        self.frames.store(frames, Ordering::Relaxed);
        self.sequence.fetch_add(1, Ordering::Release);
    }

    pub(super) fn read(&self) -> Option<StreamingVoiceCursor> {
        let before = self.sequence.load(Ordering::Acquire);
        if before & 1 != 0 {
            return None;
        }
        let cursor = StreamingVoiceCursor {
            generation: self.generation.load(Ordering::Acquire),
            consumed_frames: self.frames.load(Ordering::Acquire),
        };
        (before == self.sequence.load(Ordering::Acquire)).then_some(cursor)
    }
}

/// A source-to-output mapping prepared alongside PCM. Its allocation and final
/// destruction belong to the producer; consumption only publishes atomics.
pub(crate) struct StreamPlayback {
    ring: Arc<StreamingVoiceRing>,
    generation: u64,
    start: f64,
    end: u64,
    step: f64,
    sample: u64,
    frames: usize,
}

impl StreamPlayback {
    pub(crate) fn consume(&self, start: u64, end: u64) {
        let until = end.min(self.sample.saturating_add(self.frames as u64));
        if until <= start.max(self.sample) {
            return;
        }
        let frames = acacia_audio_core::resample::snap_source_frame(
            self.start + (until - self.sample) as f64 * self.step,
        )
        .floor() as u64;
        self.ring
            .playback
            .publish(self.generation, frames.min(self.end));
    }
}

impl Drop for StreamPlayback {
    fn drop(&mut self) {
        self.ring.pending_playback.fetch_sub(1, Ordering::Release);
    }
}

impl StreamingVoiceConsumer {
    pub(crate) fn route_delivery(&mut self, queue: DeliveryQueue) {
        self.ring.deferred_playback.store(true, Ordering::Release);
        self.delivery = Some(queue);
    }
}

impl StreamingVoiceSource {
    pub(super) fn processing_cursor_inner(&self) -> StreamingVoiceCursor {
        StreamingVoiceCursor {
            generation: self.generation,
            consumed_frames: self.ring.consumed_frames.load(Ordering::Acquire),
        }
    }

    pub(crate) fn playback_route(&self) -> StreamPlaybackRoute {
        if !self.ring.deferred_playback.load(Ordering::Acquire) {
            self.ring.playback.publish(
                self.generation,
                self.ring.consumed_frames.load(Ordering::Acquire),
            );
            self.ring.deferred_playback.store(true, Ordering::Release);
        }
        StreamPlaybackRoute {
            ring: Arc::clone(&self.ring),
            delivery: self.delivery.clone(),
        }
    }
    pub(crate) fn route_delivery(&mut self, queue: DeliveryQueue) {
        self.ring.deferred_playback.store(true, Ordering::Release);
        self.delivery = Some(queue);
    }
    pub(crate) fn stage_playback(
        &self,
        sample: u64,
        frames: usize,
        phase: f64,
        step: f64,
        consumed: usize,
    ) {
        let Some(queue) = &self.delivery else {
            return;
        };
        if frames == 0 {
            return;
        }
        let start = self.ring.consumed_frames.load(Ordering::Acquire);
        self.ring.pending_playback.fetch_add(1, Ordering::Relaxed);
        queue.stage_stream(StreamPlayback {
            ring: Arc::clone(&self.ring),
            generation: self.generation,
            start: start as f64 + phase,
            end: start.saturating_add(consumed as u64),
            step,
            sample,
            frames,
        });
    }
}
test_access! {

/// Kept with the voice while source processing reads ahead. Metadata contains
/// the captured generation and source cursor, so delivery never substitutes a
/// newer decoder cursor for the samples actually being heard.
pub(crate) struct StreamPlaybackRoute {
    ring: Arc<StreamingVoiceRing>,
    delivery: Option<DeliveryQueue>,
}
}

impl std::fmt::Debug for StreamPlaybackRoute {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamPlaybackRoute")
            .finish_non_exhaustive()
    }
}

impl StreamPlaybackRoute {
    pub(crate) fn matches(&self, stream: &StreamingVoiceSource) -> bool {
        Arc::ptr_eq(&self.ring, &stream.ring)
    }

    pub(crate) fn stage(&self, sample: u64, frames: usize, generation: u64, start: f64, end: f64) {
        if end <= start || frames == 0 {
            return;
        }
        let end_frame = acacia_audio_core::resample::snap_source_frame(end).floor() as u64;
        let Some(queue) = &self.delivery else {
            self.ring.playback.publish(generation, end_frame);
            return;
        };
        self.ring.pending_playback.fetch_add(1, Ordering::Relaxed);
        queue.stage_stream(StreamPlayback {
            ring: Arc::clone(&self.ring),
            generation,
            start,
            end: end_frame,
            step: (end - start) / frames as f64,
            sample,
            frames,
        });
    }
}
