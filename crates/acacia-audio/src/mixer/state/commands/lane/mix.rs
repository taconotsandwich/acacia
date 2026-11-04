use super::super::*;
use crate::command::MixCommand;

impl MixerEngine {
    pub(in super::super) fn apply_mix_lane(&mut self, command: MixCommand) {
        match command {
            MixCommand::SetBusHdr { bus, config } => self.graph.set_hdr(bus, config),
        }
    }
}
