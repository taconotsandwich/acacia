use acacia_rhi::{ComputeCommand, ComputePassPacket, RhiError, RhiResult};
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{MTLCommandBuffer, MTLCommandEncoder, MTLComputeCommandEncoder, MTLSize};

use super::{
    bindings::{BoundGroup, bind_compute_resources, write_immediate_data},
    device::MetalDevice,
    resources::NativeComputePipeline,
    timestamps::TimestampOrdering,
};

impl MetalDevice {
    pub(crate) fn encode_compute(
        &self,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        packet: &ComputePassPacket,
        timestamp_ordering: &mut TimestampOrdering,
    ) -> RhiResult<()> {
        let sampled = self.has_stage_timestamp_writes(packet.timestamp_writes);
        if sampled {
            timestamp_ordering.before_sampling(&self.native, command_buffer)?;
        }
        let timestamp_descriptor = self.compute_timestamp_descriptor(packet.timestamp_writes)?;
        let encoder = timestamp_descriptor
            .as_ref()
            .map_or_else(
                || command_buffer.computeCommandEncoder(),
                |descriptor| command_buffer.computeCommandEncoderWithDescriptor(descriptor),
            )
            .ok_or_else(|| RhiError::DeviceLost {
                reason: "Metal could not create a compute encoder".to_string(),
            })?;
        if let Some(label) = packet.label.as_deref() {
            encoder.setLabel(Some(&NSString::from_str(label)));
        }
        self.sample_compute_boundary(&encoder, packet.timestamp_writes, true)?;
        let mut pipeline: Option<NativeComputePipeline> = None;
        let mut groups = vec![None; self.info.capabilities.limits.max_bind_groups as usize];
        let mut immediates = Vec::new();
        let mut dispatched = false;
        for command in &packet.commands {
            match command {
                ComputeCommand::SetPipeline(handle) => {
                    let selected = self
                        .compute_pipelines
                        .lock()
                        .get(*handle)
                        .expect("core validation requires live compute pipeline handles")
                        .clone();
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
                    let group = self
                        .bind_groups
                        .lock()
                        .get(*bind_group)
                        .expect("core validation requires live bind group handles")
                        .clone();
                    let bound = BoundGroup::new(group, dynamic_offsets);
                    let destination = groups
                        .get_mut(*index as usize)
                        .expect("core validation bounds bind group indices");
                    *destination = Some(bound);
                }
                ComputeCommand::SetImmediateData { offset, data } => {
                    write_immediate_data(&mut immediates, *offset, data);
                }
                ComputeCommand::DispatchWorkgroups(counts) => {
                    let pipeline = pipeline
                        .as_ref()
                        .expect("core validation requires an active pipeline");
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
                                .extension
                                .workgroup_size
                                .expect("validated Metal compute ABI"),
                        ),
                    );
                    dispatched |= counts.iter().all(|count| *count > 0);
                }
                ComputeCommand::DispatchWorkgroupsIndirect { buffer, offset } => {
                    let pipeline = pipeline
                        .as_ref()
                        .expect("core validation requires an active pipeline");
                    let buffer = self
                        .buffers
                        .lock()
                        .get(*buffer)
                        .expect("core validation requires live indirect buffer handles")
                        .clone();
                    bind_compute_resources(
                        &encoder,
                        &pipeline.abi,
                        &groups,
                        &immediates[..pipeline.descriptor.immediate_data_size as usize],
                    )?;
                    // SAFETY: core validation proved the indirect buffer's usage and that its 12
                    // argument bytes lie inside it at this offset, and the workgroup size comes
                    // from the validated compute ABI.
                    unsafe {
                        encoder.dispatchThreadgroupsWithIndirectBuffer_indirectBufferOffset_threadsPerThreadgroup(
                            buffer.value.argument(),
                            *offset as usize,
                            mtl_size(
                                pipeline
                                    .abi
                                    .extension
                                    .workgroup_size
                                    .expect("validated Metal compute ABI"),
                            ),
                        );
                    }
                    dispatched = true;
                }
            }
        }
        self.sample_compute_boundary(&encoder, packet.timestamp_writes, false)?;
        encoder.endEncoding();
        if self.stage_timestamps() && !sampled && dispatched {
            timestamp_ordering.mark_ordinary_work();
        }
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
