use acacia_rhi::{GraphicsCapabilities, RhiError, RhiResult};

use crate::MetalEntryPointAbi;

pub(super) fn validate_immediate_size(
    size: u32,
    capabilities: &GraphicsCapabilities,
    abi: &MetalEntryPointAbi,
) -> RhiResult<()> {
    if !size.is_multiple_of(4) || abi.immediate_data_size.unwrap_or(0) != size {
        return Err(RhiError::InvalidDescriptor {
            object: "pipeline",
            reason: format!(
                "pipeline immediate-data size {size} does not match entry point '{}' ABI {:?}",
                abi.entry_point, abi.immediate_data_size
            ),
        });
    }
    if size > capabilities.limits.max_immediate_data_size {
        return Err(limit(
            "max_immediate_data_size",
            u64::from(size),
            u64::from(capabilities.limits.max_immediate_data_size),
        ));
    }
    Ok(())
}

fn limit(name: &'static str, required: u64, supported: u64) -> RhiError {
    RhiError::LimitExceeded {
        name,
        required,
        supported,
    }
}

#[cfg(test)]
#[path = "pipeline_validation_tests.rs"]
mod tests;
