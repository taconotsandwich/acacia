use super::AudioState;
use crate::stream::prefetch::AudioStreamPrefetch;
use crate::{AudioClip, AudioError};

#[derive(Default)]
pub(crate) struct DeliveryState;

impl AudioState {
    /// Decode a streamed clip's first block now and keep it resident while the
    /// handle lives. A voice of that clip then starts on its first render with
    /// the block already in its ring, without waiting on the decoder thread.
    pub fn prefetch_stream(&self, clip: &AudioClip) -> Result<AudioStreamPrefetch, AudioError> {
        AudioStreamPrefetch::new(clip, self.stream_buffers(), &self.memory())
    }
}
