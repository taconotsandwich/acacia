use crate::{ComputeCommand, ComputePassPacket, ComputePipelineHandle, RhiResult};

use super::{
    AccessPlan, BufferRange, BufferUse, CommandPosition, CommandSite, SubmissionCatalog,
    bindings::{BoundBindGroups, collect_bind_group_accesses, set_bind_group},
};

/// An indirect dispatch argument record is three `u32` workgroup counts.
const INDIRECT_DISPATCH_SIZE: u64 = 12;

pub(super) fn collect_compute_accesses(
    operation: usize,
    packet: &ComputePassPacket,
    catalog: &dyn SubmissionCatalog,
    plan: &mut AccessPlan,
) -> RhiResult<()> {
    let mut state = ComputeAccessState {
        pipeline: None,
        bind_groups: BoundBindGroups::new(),
    };
    for (command_index, command) in packet.commands.iter().enumerate() {
        let position = CommandPosition {
            operation,
            site: CommandSite::Command(command_index),
        };
        match command {
            ComputeCommand::SetPipeline(pipeline) => state.pipeline = Some(*pipeline),
            ComputeCommand::SetBindGroup {
                index,
                bind_group,
                dynamic_offsets,
            } => set_bind_group(&mut state.bind_groups, *index, *bind_group, dynamic_offsets),
            ComputeCommand::SetImmediateData { offset: _, data: _ } => {
                // Immediate bytes are inline state, so they name no buffer or texture.
            }
            ComputeCommand::DispatchWorkgroups(_size) => {
                state.collect_dispatch(position, catalog, plan)?;
            }
            ComputeCommand::DispatchWorkgroupsIndirect { buffer, offset } => {
                state.collect_dispatch(position, catalog, plan)?;
                plan.push_buffer(
                    position,
                    *buffer,
                    BufferRange {
                        offset: *offset,
                        size: Some(INDIRECT_DISPATCH_SIZE),
                    },
                    BufferUse::IndirectRead,
                    catalog,
                )?;
            }
        }
    }
    Ok(())
}

struct ComputeAccessState {
    pipeline: Option<ComputePipelineHandle>,
    bind_groups: BoundBindGroups,
}

impl ComputeAccessState {
    fn collect_dispatch(
        &self,
        position: CommandPosition,
        catalog: &dyn SubmissionCatalog,
        plan: &mut AccessPlan,
    ) -> RhiResult<()> {
        let Some(handle) = self.pipeline else {
            return Ok(());
        };
        let pipeline = catalog.resolve_compute_pipeline(handle)?;
        collect_bind_group_accesses(
            position,
            &pipeline.descriptor.bind_group_layouts,
            &self.bind_groups,
            catalog,
            plan,
        )
    }
}
