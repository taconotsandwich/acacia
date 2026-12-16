use crate::{DescriptorValidationError, GraphicsCapabilities, RhiResult};

use super::super::common::{invalid_descriptor, limit};

pub fn validate_compute_workgroup(
    workgroup_size: [u32; 3],
    workgroup_memory_size: u32,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    for (actual, supported) in workgroup_size
        .into_iter()
        .zip(capabilities.limits.max_compute_workgroup_size)
    {
        if actual > supported {
            return Err(limit(
                "max_compute_workgroup_size",
                u64::from(actual),
                u64::from(supported),
            ));
        }
    }
    let invocations = workgroup_size
        .into_iter()
        .try_fold(1u32, u32::checked_mul)
        .ok_or(invalid_descriptor(
            "compute pipeline",
            DescriptorValidationError::ComputeWorkgroupSizeOverflow { workgroup_size },
        ))?;
    if invocations > capabilities.limits.max_compute_invocations_per_workgroup {
        return Err(limit(
            "max_compute_invocations_per_workgroup",
            u64::from(invocations),
            u64::from(capabilities.limits.max_compute_invocations_per_workgroup),
        ));
    }
    if workgroup_memory_size > capabilities.limits.max_compute_workgroup_storage_size {
        return Err(limit(
            "max_compute_workgroup_storage_size",
            u64::from(workgroup_memory_size),
            u64::from(capabilities.limits.max_compute_workgroup_storage_size),
        ));
    }
    Ok(())
}
