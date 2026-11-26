use super::*;

/// Observes a streaming voice without the right to claim it or the claimed
/// source's sample storage.
#[derive(Clone)]
pub struct StreamingVoiceMonitor {
    ring: Arc<StreamingVoiceRing>,
}

impl StreamingVoiceMonitor {
    pub fn sample_rate(&self) -> u32 {
        self.ring.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.ring.channels
    }

    pub fn capacity_frames(&self) -> usize {
        self.ring.capacity_frames.load(Ordering::Acquire)
    }

    pub fn cursor(&self) -> Option<StreamingVoiceCursor> {
        self.ring.cursor()
    }

    /// Returns cumulative missing source frames replaced with silence.
    /// Multichannel frames count once; flushes and end-of-stream tails are not
    /// underruns.
    pub fn underrun_frames(&self) -> u64 {
        self.ring.underrun_frames.load(Ordering::Acquire)
    }

    /// Returns a snapshot of complete frames currently queued in the ring.
    pub fn buffered_frames(&self) -> usize {
        self.ring.buffered_frames()
    }

    /// Returns whether the one-shot consumer token has ever been claimed.
    pub fn is_claimed(&self) -> bool {
        self.ring.consumer_claimed.load(Ordering::Acquire)
    }

    /// Returns whether the claimed source is still active.
    pub fn is_active(&self) -> bool {
        self.ring.consumer_active.load(Ordering::Acquire)
            || self.ring.pending_playback.load(Ordering::Acquire) != 0
    }

    /// Returns the generation whose final queued frame the consumer drained.
    ///
    /// A voice stopped or stolen before reaching its matching end marker does
    /// not publish a generation here.
    pub fn ended_generation(&self) -> Option<u64> {
        let generation = self.ring.consumer_ended_generation.load(Ordering::Acquire);
        if self.ring.deferred_playback.load(Ordering::Acquire) && self.is_active() {
            let cursor = self.cursor()?;
            if cursor.generation != generation
                || cursor.consumed_frames < self.ring.consumed_frames.load(Ordering::Acquire)
            {
                return None;
            }
        }
        (generation != 0).then_some(generation)
    }

    /// Returns whether this handle is the ring's only remaining owner.
    ///
    /// An off-thread owner can use this after a voice becomes inactive to
    /// ensure the audio thread has released its `Arc` before reclaiming the
    /// fixed ring allocation.
    pub fn is_released(&self) -> bool {
        !self.is_active() && Arc::strong_count(&self.ring) == 1
    }
}

impl fmt::Debug for StreamingVoiceMonitor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StreamingVoiceMonitor")
            .field("sample_rate", &self.ring.sample_rate)
            .field("channels", &self.ring.channels)
            .field(
                "capacity_frames",
                &self.ring.capacity_frames.load(Ordering::Acquire),
            )
            .finish()
    }
}

impl StreamingVoiceConsumer {
    /// Returns a handle that observes this voice after the consumer is
    /// claimed or moved.
    pub fn monitor(&self) -> StreamingVoiceMonitor {
        StreamingVoiceMonitor {
            ring: Arc::clone(&self.ring),
        }
    }
}
