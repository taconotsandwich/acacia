use super::*;
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::AudioMemoryInternal;
test_access! {

#[allow(
    clippy::redundant_allocation,
    reason = "Preallocate the mailbox envelope off the audio thread."
)]
pub(crate) struct PreparedStreamBuffer {
    buffer: Arc<buffer::StreamBuffer>,
    envelope: Box<Arc<buffer::StreamBuffer>>,
    channels: u16,
}
}

fn validate_capacity(capacity_frames: usize, channels: u16) -> Result<usize, AudioError> {
    capacity_frames
        .checked_mul(usize::from(channels))
        .filter(|samples| *samples > 0)
        .ok_or(AudioError::InvalidParameter {
            name: "stream capacity",
            reason: "must contain a nonzero, representable sample count",
        })
}

impl StreamingVoiceProducer {
    /// Replace the PCM ring without changing its generation or queued samples.
    /// Allocation, copying and reclamation run on the producer thread. The
    /// consumer adopts the storage at its next read and keeps resampler history.
    /// Returns false while a prior replacement awaits consumption, or when a
    /// smaller ring cannot yet hold all unread frames. Those cases change nothing.
    pub fn try_resize_buffer(&mut self, capacity_frames: usize) -> Result<bool, AudioError> {
        validate_capacity(capacity_frames, self.ring.channels)?;
        self.reclaim_buffer();
        if capacity_frames == self.buffer.capacity_frames {
            return Ok(true);
        }
        if self.resize_pending || self.buffered_frames() > capacity_frames {
            return Ok(false);
        }
        let mut prepared = Some(self.prepare_buffer(capacity_frames)?);
        Ok(self.install_buffer(&mut prepared))
    }

    pub(crate) fn prepare_buffer(
        &self,
        capacity_frames: usize,
    ) -> Result<PreparedStreamBuffer, AudioError> {
        let samples = validate_capacity(capacity_frames, self.ring.channels)?;
        let bytes = buffer::sample_bytes(samples)?;
        let reservation = self
            .memory
            .as_ref()
            .map(|memory| memory.reserve(acacia_audio_core::AudioMemoryCategory::Streams, bytes))
            .transpose()?;
        let buffer = Arc::new(
            buffer::StreamBuffer::new(capacity_frames, self.ring.channels, 0, reservation).ok_or(
                AudioError::InvalidParameter {
                    name: "stream capacity",
                    reason: "could not allocate replacement storage",
                },
            )?,
        );
        Ok(PreparedStreamBuffer {
            envelope: Box::new(Arc::clone(&buffer)),
            buffer,
            channels: self.ring.channels,
        })
    }

    pub(crate) fn buffer_change_pending(&self) -> bool {
        self.resize_pending
    }

    /// Consume prepared storage only after unread PCM fits and the preceding
    /// handoff was acknowledged. No allocation can fail after admission.
    pub(crate) fn install_buffer(&mut self, prepared: &mut Option<PreparedStreamBuffer>) -> bool {
        self.reclaim_buffer();
        let Some(next) = prepared.as_ref() else {
            return true;
        };
        assert_eq!(next.channels, self.ring.channels);
        let capacity_frames = next.buffer.capacity_frames;
        if capacity_frames == self.buffer.capacity_frames {
            *prepared = None;
            return true;
        }
        let read_position = self.ring.read_position.load(Ordering::Acquire);
        let unread = self.write_position.wrapping_sub(read_position);
        if self.resize_pending || unread > capacity_frames as u64 {
            return false;
        }
        let channels = usize::from(self.ring.channels);
        let buffer = &next.buffer;
        for frame in 0..unread {
            let position = read_position.wrapping_add(frame);
            let old = self.buffer.slot_start(position);
            let new = buffer.slot_start(position);
            for channel in 0..channels {
                // Only this producer stores PCM, and here it only loads the
                // old storage, as a concurrent consumer may. The new storage
                // stays private until the mailbox publishes it.
                buffer.slots[new + channel].store(
                    self.buffer.slots[old + channel].load(Ordering::Relaxed),
                    Ordering::Relaxed,
                );
            }
        }
        let next = prepared.take().expect("prepared stream buffer");
        next.buffer
            .write_position
            .store(self.write_position, Ordering::Release);
        self.buffer = next.buffer;
        self.ring
            .capacity_frames
            .store(capacity_frames, Ordering::Release);
        self.resize_pending = true;
        self.ring.pending_buffer.put(next.envelope);
        if self.buffered_frames() >= self.prebuffer_frames() {
            self.prime();
        }
        true
    }

    pub(super) fn reclaim_buffer(&mut self) {
        if let Some(retired) = self.ring.retired_buffer.take() {
            drop(retired);
            self.resize_pending = false;
        }
    }
}

#[allow(
    clippy::redundant_allocation,
    reason = "Move the mailbox envelope intact instead of freeing it on the audio thread."
)]
pub(super) fn adopt_buffer(ring: &StreamingVoiceRing, buffer: &mut Box<Arc<buffer::StreamBuffer>>) {
    if let Some(next) = ring.pending_buffer.take() {
        let previous = std::mem::replace(buffer, next);
        // There is at most one replacement in flight. The producer cannot
        // publish another until it takes this acknowledgement, so put cannot
        // overwrite or destroy an earlier retired box on the audio thread.
        ring.retired_buffer.put(previous);
    }
}

#[cfg(test)]
#[path = "../../tests/stream/resize.rs"]
mod tests;
