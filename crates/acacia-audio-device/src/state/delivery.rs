use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_voice::stream::prefetch::AudioStreamPrefetchInternal;
use std::sync::Arc;

use super::AudioState;
use crate::AudioBankLease;
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioClip, AudioError};
use acacia_audio_voice::stream::prefetch::AudioStreamPrefetch;

#[derive(Default)]
pub(crate) struct DeliveryState {
    /// The banks holding what resident language documents mean in the language.
    language_leases: DspBuffer<Arc<AudioBankLease>>,
}

impl AudioState {
    /// Decode a streamed clip's first block now and keep it resident while the
    /// handle lives. A voice of that clip then starts on its first render with
    /// the block already in its ring, without waiting on the decoder thread.
    pub fn prefetch_stream(&self, clip: &AudioClip) -> Result<AudioStreamPrefetch, AudioError> {
        AudioStreamPrefetch::new(clip, self.stream_buffers(), &self.memory())
    }

    /// Select the language language documents resolve to. Running voices keep
    /// what they play and new starts resolve in the new language. Every resident
    /// document's asset in that language must already be in a bank that is not
    /// unloading, or this fails and the old language and its banks stand. A
    /// document loaded later is retained by the next call, which may name the
    /// same language.
    pub fn set_language(&mut self, language: &str) -> Result<(), AudioError> {
        let retained = self.banks.switch_language(language)?;
        // Replaced only now, so the old language's banks outlast the retain.
        self.lanes.delivery.language_leases = retained;
        Ok(())
    }

    pub fn language(&self) -> Option<String> {
        self.banks.language()
    }
}
