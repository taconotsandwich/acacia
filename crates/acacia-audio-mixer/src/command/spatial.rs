use acacia_audio_core::AudioVoiceId;
use acacia_audio_spatial::spatial::paths::VoicePaths;

#[derive(Debug)]
pub enum SpatialCommand {
    /// Replace what the room graph found for one voice.
    SetVoicePaths { voice_id: AudioVoiceId, paths: VoicePaths },
}

impl SpatialCommand {
    pub(super) fn route_delivery(&mut self, _queue: acacia_audio_voice::voice::monitor::delivery::DeliveryQueue) {}

    pub(super) fn report_retired(&self, _state: acacia_audio_core::AudioRenderState, _sample: u64) {}
}
