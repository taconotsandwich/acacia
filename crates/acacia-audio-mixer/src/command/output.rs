use acacia_audio_spatial::PreparedSpatializers;

#[derive(Debug)]
pub enum OutputCommand {
    /// Replace a voice's spatializer. `None` selects the mixer's own renderer.
    SetVoiceSpatializer {
        voice_id: acacia_audio_core::VoiceId,
        spatializer: Option<Box<PreparedSpatializers>>,
    },
}

impl OutputCommand {
    pub(super) fn route_delivery(
        &mut self,
        _queue: acacia_audio_voice::voice::monitor::delivery::DeliveryQueue,
    ) {
        match self {
            Self::SetVoiceSpatializer { .. } => {}
        }
    }

    pub(super) fn report_retired(
        &self,
        _state: acacia_audio_voice::voice::monitor::PlaybackState,
        _sample: u64,
    ) {
        match self {
            Self::SetVoiceSpatializer { .. } => {}
        }
    }
}
