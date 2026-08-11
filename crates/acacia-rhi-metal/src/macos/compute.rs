use acacia_rhi::{BufferUsages, ComputeCommand, ComputePassPacket, RhiError, RhiResult};
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{MTLCommandBuffer, MTLCommandEncoder, MTLComputeCommandEncoder, MTLSize};

use super::{
    bindings::{
        bind_compute_resources, validate_bound_groups, validate_immediate_range,
        write_immediate_data, BoundGroup,
    },
    device::MetalDevice,
    resources::NativeComputePipeline,
};

impl MetalDevice {
    pub(crate) fn encode_compute(
        &self,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        packet: &ComputePassPacket,
        operation: usize,
    ) -> RhiResult<()> {
        if packet.timestamp_writes.is_some() {
            return Err(RhiError::Unsupported {
                operation: "Metal timestamp writes are not advertised",
            });
        }
        let encoder =
            command_buffer
                .computeCommandEncoder()
                .ok_or_else(|| RhiError::DeviceLost {
                    reason: "Metal could not create a compute encoder".to_string(),
                })?;
        if let Some(label) = packet.label.as_deref() {
            encoder.setLabel(Some(&NSString::from_str(label)));
        }
        let mut pipeline: Option<NativeComputePipeline> = None;
        let mut groups = vec![None; self.info.capabilities.limits.max_bind_groups as usize];
        let mut immediates = Vec::new();
        for (command_index, command) in packet.commands.iter().enumerate() {
            match command {
                ComputeCommand::SetPipeline(handle) => {
                    let selected = self.compute_pipelines.lock().get(*handle)?.clone();
                    encoder.setComputePipelineState(&selected.value);
                    immediates.resize(
                        immediates
                            .len()
                            .max(selected.descriptor.immediate_data_size as usize),
                        0,
                    );
                    pipeline = Some(selected);
                }
                ComputeCommand::SetBindGroup {
                    index,
                    bind_group,
                    dynamic_offsets,
                } => {
                    let group = self.bind_groups.lock().get(*bind_group)?.clone();
                    let bound = BoundGroup::new(group, dynamic_offsets)?;
                    let destination = groups.get_mut(*index as usize).ok_or_else(|| {
                        invalid(
                            operation,
                            command_index,
                            "bind group index exceeds the device limit",
                        )
                    })?;
                    *destination = Some(bound);
                }
                ComputeCommand::SetImmediateData { offset, data } => {
                    // wgpu required an active pipeline and bounded the write by
                    // its layout; this backend only checked the device limit.
                    let size = pipeline
                        .as_ref()
                        .ok_or_else(|| {
                            invalid(
                                operation,
                                command_index,
                                "command requires an active pipeline",
                            )
                        })?
                        .descriptor
                        .immediate_data_size;
                    validate_immediate_range(size, *offset, data.len())?;
                    write_immediate_data(
                        &mut immediates,
                        self.info.capabilities.limits.max_immediate_data_size,
                        *offset,
                        data,
                    )?;
                }
                ComputeCommand::DispatchWorkgroups(counts) => {
                    let pipeline = pipeline.as_ref().ok_or_else(|| {
                        invalid(
                            operation,
                            command_index,
                            "dispatch requires an active pipeline",
                        )
                    })?;
                    validate_bound_groups(
                        &pipeline.descriptor.bind_group_layouts,
                        &pipeline.binding_requirements,
                        &groups,
                    )?;
                    bind_compute_resources(
                        &encoder,
                        &pipeline.abi,
                        &groups,
                        &immediates[..pipeline.descriptor.immediate_data_size as usize],
                    )?;
                    encoder.dispatchThreadgroups_threadsPerThreadgroup(
                        mtl_size(*counts),
                        mtl_size(
                            pipeline
                                .abi
                                .workgroup_size
                                .expect("validated Metal compute ABI"),
                        ),
                    );
                }
                ComputeCommand::DispatchWorkgroupsIndirect { buffer, offset } => {
                    let pipeline = pipeline.as_ref().ok_or_else(|| {
                        invalid(
                            operation,
                            command_index,
                            "dispatch requires an active pipeline",
                        )
                    })?;
                    let buffer = self.buffers.lock().get(*buffer)?.clone();
                    if !buffer.descriptor.usage.contains(BufferUsages::INDIRECT)
                        || offset
                            .checked_add(12)
                            .is_none_or(|end| end > buffer.descriptor.size)
                    {
                        return Err(invalid(
                            operation,
                            command_index,
                            "indirect dispatch range or usage is invalid",
                        ));
                    }
                    validate_bound_groups(
                        &pipeline.descriptor.bind_group_layouts,
                        &pipeline.binding_requirements,
                        &groups,
                    )?;
                    bind_compute_resources(
                        &encoder,
                        &pipeline.abi,
                        &groups,
                        &immediates[..pipeline.descriptor.immediate_data_size as usize],
                    )?;
                    unsafe {
                        encoder.dispatchThreadgroupsWithIndirectBuffer_indirectBufferOffset_threadsPerThreadgroup(&buffer.value, *offset as usize, mtl_size(pipeline.abi.workgroup_size.expect("validated Metal compute ABI")));
                    }
                }
            }
        }
        encoder.endEncoding();
        Ok(())
    }
}

fn mtl_size(value: [u32; 3]) -> MTLSize {
    MTLSize {
        width: value[0] as usize,
        height: value[1] as usize,
        depth: value[2] as usize,
    }
}

fn invalid(operation: usize, command: usize, reason: impl Into<String>) -> RhiError {
    RhiError::InvalidCommand {
        operation,
        command: Some(command),
        reason: reason.into(),
    }
}
