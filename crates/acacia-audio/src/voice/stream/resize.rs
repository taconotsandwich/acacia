use super::*;
use crate::AudioError;

impl StreamingVoiceProducer {
    /// Replace the PCM ring without changing its generation or queued samples.
    /// Allocation, copying and reclamation run on the producer thread. The
    /// consumer adopts the storage at its next read and keeps resampler history.
    /// Returns false while a prior replacement awaits consumption, or when a
    /// smaller ring cannot yet hold all unread frames. Those cases change nothing.
    pub fn try_resize_buffer(&mut self, capacity_frames: usize) -> Result<bool, AudioError> {
        let invalid = |reason| AudioError::InvalidParameter {
            name: "stream capacity",
            reason,
        };
        capacity_frames
            .checked_mul(usize::from(self.ring.channels))
            .filter(|samples| *samples > 0)
            .ok_or_else(|| invalid("must contain a nonzero, representable sample count"))?;
        self.reclaim_buffer();
        if capacity_frames == self.buffer.capacity_frames {
            return Ok(true);
        }
        if self.resize_pending {
            return Ok(false);
        }
        let read_position = self.ring.read_position.load(Ordering::Acquire);
        let unread = self.write_position.wrapping_sub(read_position);
        if unread > capacity_frames as u64 {
            return Ok(false);
        }
        let buffer =
            buffer::StreamBuffer::new(capacity_frames, self.ring.channels, self.write_position)
                .ok_or_else(|| invalid("could not allocate replacement storage"))?;
        let channels = usize::from(self.ring.channels);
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
        let buffer = Arc::new(buffer);
        self.buffer = Arc::clone(&buffer);
        self.ring
            .capacity_frames
            .store(capacity_frames, Ordering::Release);
        self.resize_pending = true;
        self.ring.pending_buffer.put(Box::new(buffer));
        if self.buffered_frames() >= capacity_frames.div_ceil(4) {
            self.prime();
        }
        Ok(true)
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
