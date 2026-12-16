use acacia_rhi::{DescriptorValidationError, GraphicsCapabilities, RhiError, RhiResult, ShaderAbiEntry};

use crate::MetalEntryPointExtension;

pub(super) fn validate_immediate_size(
    size: u32,
    capabilities: &GraphicsCapabilities,
    abis: &[&ShaderAbiEntry<MetalEntryPointExtension>],
) -> RhiResult<()> {
    if !size.is_multiple_of(acacia_rhi::IMMEDIATE_DATA_ALIGNMENT) {
        return Err(RhiError::InvalidDescriptor {
            object: "pipeline",
            reason: DescriptorValidationError::ImmediateDataSizeMisaligned {
                size,
                alignment: acacia_rhi::IMMEDIATE_DATA_ALIGNMENT,
            },
        });
    }
    let mut expected = None;
    for abi in abis {
        let Some(required) = abi.extension.immediate_data_size else {
            continue;
        };
        if let Some(first) = expected
            && first != required
        {
            return Err(RhiError::InvalidDescriptor {
                object: "pipeline",
                reason: DescriptorValidationError::IncompatibleStageImmediateDataSizes {
                    first,
                    second: required,
                },
            });
        }
        expected = Some(required);
    }
    let expected = expected.unwrap_or(0);
    if size != expected {
        return Err(RhiError::InvalidDescriptor {
            object: "pipeline",
            reason: DescriptorValidationError::ImmediateDataSizeMismatch {
                actual: size as usize,
                expected,
            },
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
