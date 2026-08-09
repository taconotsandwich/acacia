use crate::{
    BufferDescriptor, BufferUsages, GraphicsCapabilities, MemoryIntent, RhiError, RhiResult,
};

use super::super::common::invalid_descriptor;

pub fn validate_buffer_descriptor(
    descriptor: &BufferDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if descriptor.size == 0 || descriptor.usage.is_empty() {
        return Err(invalid_descriptor(
            "buffer",
            "size and usage must be nonzero",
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
            "transient attachment memory is only valid for textures",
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
            "MAP_READ may only be combined with COPY_DST",
        ));
    }
    if descriptor.memory != MemoryIntent::CpuReadback {
        return Err(invalid_descriptor(
            "buffer",
            "MAP_READ requires CpuReadback memory intent",
        ));
    }
    Ok(())
}
