use crate::{CommandPacket, FrameOperation, GraphicsCapabilities, OrderedSubmission, RhiResult};

use super::{
    common::validate_timestamps, compute::validate_compute, render::validate_render,
    transfer::validate_transfer,
};

impl CommandPacket {
    pub fn validate(&self, capabilities: &GraphicsCapabilities) -> RhiResult<()> {
        self.validate_from(capabilities, 0)
    }

    fn validate_from(
        &self,
        capabilities: &GraphicsCapabilities,
        operation_base: usize,
    ) -> RhiResult<()> {
        for (operation_index, operation) in self.operations.iter().enumerate() {
            let operation_index = operation_base + operation_index;
            match operation {
                FrameOperation::Render(packet) => {
                    validate_render(operation_index, packet, capabilities)?;
                }
                FrameOperation::Compute(packet) => {
                    validate_timestamps(
                        operation_index,
                        packet.timestamp_writes,
                        capabilities.features,
                    )?;
                    validate_compute(operation_index, &packet.commands, capabilities)?;
                }
                FrameOperation::Transfer(packet) => {
                    validate_transfer(operation_index, &packet.commands, capabilities.features)?;
                }
            }
        }
        Ok(())
    }
}

impl OrderedSubmission {
    pub fn validate(&self, capabilities: &GraphicsCapabilities) -> RhiResult<()> {
        let mut operation_base = 0;
        for packet in &self.packets {
            packet.validate_from(capabilities, operation_base)?;
            operation_base += packet.operations.len();
        }
        Ok(())
    }
}
