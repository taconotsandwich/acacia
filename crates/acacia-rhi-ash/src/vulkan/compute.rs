use std::sync::Arc;

use acacia_rhi::{ComputeCommand, RhiResult};
use ash::vk;

use super::{
    device::VulkanDevice, pass_state::PassState, pipelines::NativeComputePipeline,
    submission_lifetime::RecordingResources,
};

pub(super) struct ComputeRecorder<'a> {
    device: &'a VulkanDevice,
    command_buffer: vk::CommandBuffer,
    operation: Option<usize>,
    pipeline: Option<Arc<NativeComputePipeline>>,
    state: PassState,
}

impl<'a> ComputeRecorder<'a> {
    pub fn new(device: &'a VulkanDevice, command_buffer: vk::CommandBuffer) -> Self {
        Self {
            device,
            command_buffer,
            operation: None,
            pipeline: None,
            state: PassState::default(),
        }
    }

    pub fn record(
        &mut self,
        resources: &mut RecordingResources,
        operation: usize,
        command: &ComputeCommand,
    ) -> RhiResult<()> {
        if self.operation != Some(operation) {
            self.operation = Some(operation);
            self.pipeline = None;
            self.state.clear();
        }
        match command {
            ComputeCommand::SetPipeline(handle) => {
                let pipeline = resources.retain_compute_pipeline(self.device, *handle)?;
                // SAFETY: the pipeline belongs to this device and recording resources retain it
                // until the submitted command buffer finishes.
                unsafe {
                    self.device.owner.raw().cmd_bind_pipeline(
                        self.command_buffer,
                        vk::PipelineBindPoint::COMPUTE,
                        pipeline.value,
                    );
                }
                self.state
                    .prepare_immediate_data(pipeline.descriptor.immediate_data_size);
                self.pipeline = Some(pipeline);
                Ok(())
            }
            ComputeCommand::SetBindGroup {
                index,
                bind_group,
                dynamic_offsets,
            } => self.state.set_bind_group(
                self.device,
                resources,
                *index,
                *bind_group,
                dynamic_offsets,
            ),
            ComputeCommand::SetImmediateData { offset, data } => {
                self.state.set_immediate_data(*offset, data);
                Ok(())
            }
            ComputeCommand::DispatchWorkgroups(size) => {
                self.bind_dispatch_state();
                // SAFETY: core validation checked nonzero workgroup counts against device limits
                // and requires a compatible active pipeline and bind groups.
                unsafe {
                    self.device.owner.raw().cmd_dispatch(
                        self.command_buffer,
                        size[0],
                        size[1],
                        size[2],
                    );
                }
                Ok(())
            }
            ComputeCommand::DispatchWorkgroupsIndirect { buffer, offset } => {
                let buffer = resources.retain_buffer(self.device, *buffer)?;
                self.bind_dispatch_state();
                // SAFETY: core validation checked the indirect range and usage; the barrier
                // schedule established indirect-read access and the buffer remains retained.
                unsafe {
                    self.device.owner.raw().cmd_dispatch_indirect(
                        self.command_buffer,
                        buffer.value,
                        *offset,
                    );
                }
                Ok(())
            }
        }
    }

    fn bind_dispatch_state(&self) {
        let pipeline = self
            .pipeline
            .as_ref()
            .expect("core validation requires a compute pipeline before dispatch");
        self.state.push_immediate_data(
            self.device,
            self.command_buffer,
            pipeline.layout.value,
            pipeline.layout.immediate_stages,
            pipeline.descriptor.immediate_data_size,
        );
        self.state.bind_groups(
            self.device,
            self.command_buffer,
            vk::PipelineBindPoint::COMPUTE,
            pipeline.layout.value,
            pipeline.descriptor.bind_group_layouts.len(),
        );
    }
}
