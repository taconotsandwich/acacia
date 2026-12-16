use crate::{
    BufferDescriptor, BufferUsages, DescriptorValidationError, GraphicsCapabilities, MemoryIntent, RhiError, RhiResult,
};

use super::super::common::invalid_descriptor;

pub fn validate_buffer_descriptor(descriptor: &BufferDescriptor, capabilities: &GraphicsCapabilities) -> RhiResult<()> {
    if descriptor.size == 0 {
        return Err(invalid_descriptor("buffer", DescriptorValidationError::ZeroBufferSize));
    }
    if descriptor.usage.is_empty() {
        return Err(invalid_descriptor(
            "buffer",
            DescriptorValidationError::EmptyBufferUsage,
        ));
    }
    if descriptor.size > capabilities.limits.max_buffer_size {
        return Err(RhiError::LimitExceeded {
            name: "max_buffer_size",
            required: descriptor.size,
            supported: capabilities.limits.max_buffer_size,
        });
    }
    validate_mapped_buffer_descriptor(descriptor)?;
    if descriptor.memory == MemoryIntent::TransientAttachment {
        return Err(invalid_descriptor(
            "buffer",
            DescriptorValidationError::TransientMemoryOnBuffer,
        ));
    }
    Ok(())
}

fn validate_mapped_buffer_descriptor(descriptor: &BufferDescriptor) -> RhiResult<()> {
    if !descriptor.usage.contains(BufferUsages::MAP_READ) {
        return Ok(());
    }
    if !(BufferUsages::MAP_READ | BufferUsages::COPY_DST).contains(descriptor.usage) {
        return Err(invalid_descriptor(
            "buffer",
            DescriptorValidationError::MapReadInvalidUsageCombination {
                usage: descriptor.usage,
            },
        ));
    }
    if descriptor.memory != MemoryIntent::CpuReadback {
        return Err(invalid_descriptor(
            "buffer",
            DescriptorValidationError::MapReadRequiresCpuReadback {
                memory: descriptor.memory,
            },
        ));
    }
    Ok(())
}
