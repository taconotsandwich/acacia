use crate::{CommandValidationError, ComputeCommand, GraphicsCapabilities, RhiResult};

use super::{
    common::{invalid, validate_immediate_data, validate_indirect_buffer_range},
    pass::PassBindings,
    resolver::{ResolvedComputePipeline, ValidationResolver},
};

pub(super) fn validate_compute(
    operation: usize,
    commands: &[ComputeCommand],
    capabilities: &GraphicsCapabilities,
    resolver: &dyn ValidationResolver,
) -> RhiResult<()> {
    let mut pipeline: Option<ResolvedComputePipeline> = None;
    let mut bind_groups = PassBindings::new(capabilities);
    for (command_index, command) in commands.iter().enumerate() {
        let command_position = Some(command_index);
        match command {
            ComputeCommand::SetPipeline(handle) => {
                pipeline = Some(resolver.resolve_compute_pipeline(*handle)?);
            }
            ComputeCommand::SetBindGroup {
                index,
                bind_group,
                dynamic_offsets,
            } => bind_groups.set(
                operation,
                command_position,
                *index,
                *bind_group,
                dynamic_offsets,
                resolver,
            )?,
            ComputeCommand::SetImmediateData { offset, data } => validate_immediate_data(
                operation,
                command_position,
                *offset,
                data,
                capabilities,
                pipeline
                    .as_ref()
                    .map(|pipeline| pipeline.descriptor.immediate_data_size),
            )?,
            ComputeCommand::DispatchWorkgroups(size) => {
                let pipeline = require_pipeline(operation, command_position, &pipeline)?;
                if size.contains(&0)
                    || size
                        .iter()
                        .any(|value| *value > capabilities.limits.max_compute_workgroups_per_dimension)
                {
                    return Err(invalid(
                        operation,
                        command_position,
                        CommandValidationError::InvalidDispatchDimensions {
                            workgroups: *size,
                            max_per_dimension: capabilities.limits.max_compute_workgroups_per_dimension,
                        },
                    ));
                }
                validate_dispatch(operation, command_position, pipeline, &bind_groups)?;
            }
            ComputeCommand::DispatchWorkgroupsIndirect { buffer, offset } => {
                let pipeline = require_pipeline(operation, command_position, &pipeline)?;
                validate_indirect_buffer_range(operation, command_position, *buffer, *offset, 12, resolver)?;
                validate_dispatch(operation, command_position, pipeline, &bind_groups)?;
            }
        }
    }
    Ok(())
}

fn require_pipeline(
    operation: usize,
    command: Option<usize>,
    pipeline: &Option<ResolvedComputePipeline>,
) -> RhiResult<&ResolvedComputePipeline> {
    pipeline
        .as_ref()
        .ok_or_else(|| invalid(operation, command, CommandValidationError::NoActivePipeline))
}

fn validate_dispatch(
    operation: usize,
    command: Option<usize>,
    pipeline: &ResolvedComputePipeline,
    bind_groups: &PassBindings,
) -> RhiResult<()> {
    bind_groups.validate(
        operation,
        command,
        &pipeline.descriptor.bind_group_layouts,
        &pipeline.binding_requirements,
    )
}
