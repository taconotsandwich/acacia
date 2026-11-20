use crate::spatial::paths::VoicePaths;
use acacia_audio_core::VoiceId;
pub use acacia_audio_dsp::{PreparedSpatialParams, SpatialParams};

#[derive(Debug)]
pub enum SpatialCommand {
    /// Replace what the room graph found for one voice.
    SetVoicePaths {
        voice_id: VoiceId,
        paths: VoicePaths,
    },
}

impl SpatialCommand {
    pub(super) fn route_delivery(
        &mut self,
        _queue: crate::voice::monitor::delivery::DeliveryQueue,
    ) {
    }

    pub(super) fn report_retired(&self, _state: crate::PlaybackState, _sample: u64) {}
}
