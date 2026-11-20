use crate::HdrConfig;
use acacia_audio_core::BusId;

#[derive(Debug)]
pub enum MixCommand {
    SetBusHdr {
        bus: BusId,
        config: Option<HdrConfig>,
    },
}

impl MixCommand {
    pub(super) fn route_delivery(
        &mut self,
        _queue: crate::voice::monitor::delivery::DeliveryQueue,
    ) {
        match self {
            Self::SetBusHdr { .. } => {}
        }
    }

    pub(super) fn report_retired(&self, _state: crate::PlaybackState, _sample: u64) {
        match self {
            Self::SetBusHdr { .. } => {}
        }
    }
}
