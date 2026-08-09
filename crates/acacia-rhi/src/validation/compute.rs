use crate::{ComputeCommand, GraphicsCapabilities, ObjectKind, RhiResult};

use super::common::{
    invalid, require_aligned, require_live, require_pipeline, validate_immediate_data,
};

pub(super) fn validate_compute(
    operation: usize,
    commands: &[ComputeCommand],
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    let mut has_pipeline = false;
    for (command_index, command) in commands.iter().enumerate() {
        let command_position = Some(command_index);
        match command {
            ComputeCommand::SetPipeline(handle) => {
                require_live(
                    operation,
                    command_position,
                    ObjectKind::ComputePipeline,
                    *handle,
                )?;
                has_pipeline = true;
            }
            ComputeCommand::SetBindGroup {
                index, bind_group, ..
            } => {
                if *index >= capabilities.limits.max_bind_groups {
                    return Err(invalid(
                        operation,
                        command_position,
                        "bind group index exceeds the device limit",
                    ));
                }
                require_live(
                    operation,
                    command_position,
                    ObjectKind::BindGroup,
                    *bind_group,
                )?;
            }
            ComputeCommand::SetImmediateData { offset, data } => {
                validate_immediate_data(operation, command_position, *offset, data, capabilities)?;
            }
            ComputeCommand::DispatchWorkgroups(size) => {
                require_pipeline(operation, command_position, has_pipeline)?;
                if size.contains(&0)
                    || size.iter().any(|value| {
                        *value > capabilities.limits.max_compute_workgroups_per_dimension
                    })
                {
                    return Err(invalid(
                        operation,
                        command_position,
                        "dispatch dimensions are invalid",
                    ));
                }
            }
            ComputeCommand::DispatchWorkgroupsIndirect { buffer, offset } => {
                require_pipeline(operation, command_position, has_pipeline)?;
                require_live(operation, command_position, ObjectKind::Buffer, *buffer)?;
                require_aligned(operation, command_position, *offset, 4, "indirect offset")?;
            }
        }
    }
    Ok(())
}
