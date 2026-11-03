#[derive(Debug)]
pub enum ContainerCommand {}

impl ContainerCommand {
    pub(super) fn route_delivery(
        &mut self,
        _queue: crate::voice::monitor::delivery::DeliveryQueue,
    ) {
        match *self {}
    }

    pub(super) fn report_retired(&self, _state: crate::PlaybackState, _sample: u64) {
        match *self {}
    }
}
