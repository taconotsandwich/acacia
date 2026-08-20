use acacia_rhi::{GraphicsCapabilities, RhiError, RhiResult, ShaderAbiEntry};

use crate::MetalEntryPointExtension;

pub(super) fn validate_immediate_size(
    size: u32,
    capabilities: &GraphicsCapabilities,
    abis: &[&ShaderAbiEntry<MetalEntryPointExtension>],
) -> RhiResult<()> {
    if !size.is_multiple_of(acacia_rhi::IMMEDIATE_DATA_ALIGNMENT) {
        return Err(RhiError::InvalidDescriptor {
            object: "pipeline",
            reason: format!(
                "pipeline immediate-data size {size} is not aligned to {} bytes",
                acacia_rhi::IMMEDIATE_DATA_ALIGNMENT
            ),
        });
    }
    let mut expected = None;
    for abi in abis {
        let Some(required) = abi.extension.immediate_data_size else {
            continue;
        };
        if expected.is_some_and(|expected| expected != required) {
            return Err(RhiError::InvalidDescriptor {
                object: "pipeline",
                reason: "selected entry-point ABIs require incompatible immediate-data sizes"
                    .to_string(),
            });
        }
        expected = Some(required);
    }
    let expected = expected.unwrap_or(0);
    if size != expected {
        return Err(RhiError::InvalidDescriptor {
            object: "pipeline",
            reason: format!(
                "pipeline immediate-data size {size} does not match selected entry-point ABI requirement {expected}"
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
#[path = "../tests/macos/pipeline_validation/mod.rs"]
mod tests;
