use super::*;
use crate::voice::stream::resize::PreparedStreamBuffer;
use acacia_audio_codec::StreamBufferOptionsInternal;
test_access! {

pub(crate) struct PreparedStreamPolicy {
    buffers: acacia_audio_codec::stream::buffers::StreamBufferOptions,
    capacity_frames: usize,
    replacement: Option<PreparedStreamBuffer>,
    input: DecodeInput,
}
}

impl DecodedStream {
    pub(crate) fn prepare_policy(
        &self,
        buffers: acacia_audio_codec::stream::buffers::StreamBufferOptions,
    ) -> Result<PreparedStreamPolicy, AudioError> {
        let capacity_frames = buffers.capacity_frames(self.producer.sample_rate())?;
        let replacement = (capacity_frames != self.producer.capacity_frames())
            .then(|| self.producer.prepare_buffer(capacity_frames))
            .transpose()?;
        let samples = self
            .input
            .samples
            .len()
            .max(buffers.decode_frames as usize * usize::from(self.producer.channels()));
        let mut input = DecodeInput::new(samples, self.producer.memory())?;
        input.samples.extend_from_slice(&self.input.samples);
        Ok(PreparedStreamPolicy {
            buffers,
            capacity_frames,
            replacement,
            input,
        })
    }

    pub(crate) fn apply_policy(&mut self, policy: PreparedStreamPolicy) {
        self.read_limit.set(policy.buffers.read_chunk_bytes);
        self.buffers = policy.buffers;
        self.requested_capacity = policy.capacity_frames;
        self.replacement = policy.replacement;
        self.input = policy.input;
        self.producer
            .set_prebuffer_percent(self.buffers.prebuffer_percent);
        self.service_buffers();
    }

    pub(super) fn service_buffers(&mut self) {
        self.producer.install_buffer(&mut self.replacement);
        // A pending shrink must stop refilling the old larger target. Priming
        // must also use the reachable target while a previous handoff awaits
        // the first consumer read, or an unprimed stream could wait forever.
        if self.producer.buffered_frames() >= self.prebuffer_frames() {
            self.producer.prime();
        }
    }

    pub(super) fn effective_target_capacity(&self) -> usize {
        self.requested_capacity.min(self.producer.capacity_frames())
    }

    pub(super) fn prebuffer_frames(&self) -> usize {
        acacia_audio_codec::stream::buffers::threshold_frames(
            self.effective_target_capacity(),
            self.buffers.prebuffer_percent,
        )
    }

    pub(crate) fn activity(&self) -> (u64, u64) {
        (self.refill_count, self.decoded_frames)
    }

    pub(crate) fn add_buffer_status(
        &self,
        status: &mut acacia_audio_codec::stream::buffers::StreamBufferStatus,
    ) {
        if self.released() {
            return;
        }
        status.active_decoders += 1;
        status.pending_decoders +=
            u32::from(self.replacement.is_some() || self.producer.buffer_change_pending());
        status.buffered_frames += self.producer.buffered_frames() as u64;
        status.capacity_frames += self.producer.capacity_frames() as u64;
        status.requested_capacity_frames += self.requested_capacity as u64;
    }
}
