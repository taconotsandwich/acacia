use crate::AudioHdrConfig;
use acacia_audio_core::AudioBusId;

#[derive(Debug)]
pub enum MixCommand {
    SetBusHdr {
        bus: AudioBusId,
        config: Option<AudioHdrConfig>,
    },
}

impl MixCommand {
    pub(super) fn route_delivery(&mut self, _queue: acacia_audio_voice::voice::monitor::delivery::DeliveryQueue) {
        match self {
            Self::SetBusHdr { .. } => {}
        }
    }

    pub(super) fn report_retired(&self, _state: acacia_audio_core::AudioRenderState, _sample: u64) {
        match self {
            Self::SetBusHdr { .. } => {}
        }
    }
}
