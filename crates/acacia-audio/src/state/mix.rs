use crate::command::MixCommand;
use crate::mixer::topology::GraphLayout;
use crate::{AudioCommand, AudioError, AudioState, BusId, HdrConfig};

#[derive(Default)]
pub(crate) struct MixState;

impl AudioState {
    /// Give a bus an HDR window, or take it away with `None`. The window keeps
    /// the reduction it holds, so a change while sounds play does not click. A
    /// runtime update rebuilds the bus graph and clears every window.
    pub fn set_bus_hdr(&mut self, bus: BusId, config: Option<HdrConfig>) -> Result<(), AudioError> {
        if let Some(config) = &config {
            config.validate()?;
        }
        GraphLayout::with_config(self.runtime_config(), |layout| {
            layout
                .index(bus)
                .ok_or_else(|| AudioError::InvalidBus(bus.0.to_string()))
        })?;
        self.send_control(AudioCommand::Mix(MixCommand::SetBusHdr { bus, config }))
    }
}
