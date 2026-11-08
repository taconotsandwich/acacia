use std::{collections::HashMap, ffi::c_void, ptr::NonNull};

use acacia_rhi::{RhiError, RhiResult, ShaderAbiEntry, ShaderStage};
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLComputeCommandEncoder, MTLRenderCommandEncoder};

use crate::MetalEntryPointExtension;

use super::resources::{NativeBindGroup, NativeBindingResource};

#[derive(Clone)]
pub(crate) struct BoundGroup {
    group: NativeBindGroup,
    dynamic_offsets: HashMap<u32, u64>,
}

impl BoundGroup {
    pub(crate) fn new(group: NativeBindGroup, dynamic_offsets: &[u32]) -> Self {
        let mut resolved = HashMap::with_capacity(group.dynamic_bindings.len());
        for (binding, offset) in group.dynamic_bindings.iter().zip(dynamic_offsets) {
            resolved.insert(binding.binding, u64::from(*offset));
        }
        Self {
            group,
            dynamic_offsets: resolved,
        }
    }

    fn entry(&self, binding: u32) -> &super::resources::NativeBinding {
        self.group
            .native_entries
            .iter()
            .find(|entry| entry.binding == binding)
            .expect("bind group creation validates binding entries")
    }

    fn buffer_offset(&self, binding: u32, base: u64) -> u64 {
        base + self.dynamic_offsets.get(&binding).copied().unwrap_or(0)
    }
}

pub(crate) fn bind_render_resources(
    encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    abi: &ShaderAbiEntry<MetalEntryPointExtension>,
    groups: &[Option<BoundGroup>],
    immediate_data: &[u8],
) -> RhiResult<()> {
    if !matches!(abi.stage, ShaderStage::Vertex | ShaderStage::Fragment) {
        return Err(RhiError::InvalidDescriptor {
            object: "render pipeline",
            reason: "non-render ABI used by a render encoder".to_string(),
        });
    }
    for mapping in &abi.extension.bindings {
        let group = required_group(groups, mapping.group);
        let entry = group.entry(mapping.binding);
        match (
            &entry.resource,
            mapping.buffer,
            mapping.texture,
            mapping.sampler,
        ) {
            (NativeBindingResource::Buffer { value, offset, .. }, Some(slot), None, None) => {
                let offset = group.buffer_offset(mapping.binding, *offset) as usize;
                // SAFETY: bind group creation and submission validation keep the offset inside the
                // buffer, and the slot comes from the pipeline's validated ABI, whose compiled
                // function takes a buffer at that index.
                unsafe {
                    match abi.stage {
                        ShaderStage::Vertex => encoder.setVertexBuffer_offset_atIndex(
                            Some(value.argument()),
                            offset,
                            slot as usize,
                        ),
                        ShaderStage::Fragment => encoder.setFragmentBuffer_offset_atIndex(
                            Some(value.argument()),
                            offset,
                            slot as usize,
                        ),
                        ShaderStage::Compute => unreachable!(),
                    }
                }
            }
            // SAFETY: the slot comes from the pipeline's validated ABI, whose compiled function
            // takes a texture at that index.
            (NativeBindingResource::Texture(value), None, Some(slot), None) => unsafe {
                match abi.stage {
                    ShaderStage::Vertex => {
                        encoder.setVertexTexture_atIndex(Some(value.argument()), slot as usize)
                    }
                    ShaderStage::Fragment => {
                        encoder.setFragmentTexture_atIndex(Some(value.argument()), slot as usize)
                    }
                    ShaderStage::Compute => unreachable!(),
                }
            },
            // SAFETY: the slot comes from the pipeline's validated ABI, whose compiled function
            // takes a sampler at that index.
            (NativeBindingResource::Sampler(value), None, None, Some(slot)) => unsafe {
                match abi.stage {
                    ShaderStage::Vertex => {
                        encoder.setVertexSamplerState_atIndex(Some(value), slot as usize)
                    }
                    ShaderStage::Fragment => {
                        encoder.setFragmentSamplerState_atIndex(Some(value), slot as usize)
                    }
                    ShaderStage::Compute => unreachable!(),
                }
            },
            _ => return Err(abi_resource_mismatch(abi, mapping.group, mapping.binding)),
        }
    }
    let sizes = sizes_data(abi, groups)?;
    if let Some(slot) = abi.extension.sizes_buffer_slot {
        let pointer = NonNull::new(sizes.as_ptr().cast_mut())
            .expect("sizes metadata is nonempty")
            .cast::<c_void>();
        // SAFETY: the pointer covers `sizes`, `sizes.len() * 4` bytes that Metal copies before the
        // call returns, at the ABI's sizes-buffer slot.
        unsafe {
            match abi.stage {
                ShaderStage::Vertex => {
                    encoder.setVertexBytes_length_atIndex(pointer, sizes.len() * 4, slot as usize)
                }
                ShaderStage::Fragment => {
                    encoder.setFragmentBytes_length_atIndex(pointer, sizes.len() * 4, slot as usize)
                }
                ShaderStage::Compute => unreachable!(),
            }
        }
    }
    bind_render_immediates(encoder, abi, immediate_data)
}

fn bind_render_immediates(
    encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    abi: &ShaderAbiEntry<MetalEntryPointExtension>,
    data: &[u8],
) -> RhiResult<()> {
    let Some(slot) = abi.extension.immediates_buffer_slot else {
        return if data.is_empty() {
            Ok(())
        } else {
            Err(immediate_size_error(abi, data.len()))
        };
    };
    if data.len()
        != abi
            .extension
            .immediate_data_size
            .expect("validated Metal ABI") as usize
    {
        return Err(immediate_size_error(abi, data.len()));
    }
    let pointer = NonNull::new(data.as_ptr().cast_mut())
        .expect("immediate ABI is nonzero")
        .cast::<c_void>();
    // SAFETY: the pointer covers `data`, `data.len()` bytes that Metal copies before the call
    // returns, at the ABI's immediates slot.
    unsafe {
        match abi.stage {
            ShaderStage::Vertex => {
                encoder.setVertexBytes_length_atIndex(pointer, data.len(), slot as usize)
            }
            ShaderStage::Fragment => {
                encoder.setFragmentBytes_length_atIndex(pointer, data.len(), slot as usize)
            }
            ShaderStage::Compute => unreachable!(),
        }
    }
    Ok(())
}

pub(crate) fn bind_compute_resources(
    encoder: &ProtocolObject<dyn MTLComputeCommandEncoder>,
    abi: &ShaderAbiEntry<MetalEntryPointExtension>,
    groups: &[Option<BoundGroup>],
    immediate_data: &[u8],
) -> RhiResult<()> {
    if abi.stage != ShaderStage::Compute {
        return Err(RhiError::InvalidDescriptor {
            object: "compute pipeline",
            reason: "non-compute ABI used by a compute encoder".to_string(),
        });
    }
    for mapping in &abi.extension.bindings {
        let group = required_group(groups, mapping.group);
        let entry = group.entry(mapping.binding);
        match (
            &entry.resource,
            mapping.buffer,
            mapping.texture,
            mapping.sampler,
        ) {
            // SAFETY: bind group creation and submission validation keep the offset inside the
            // buffer, and the slot comes from the pipeline's validated ABI, whose compiled function
            // takes a buffer at that index.
            (NativeBindingResource::Buffer { value, offset, .. }, Some(slot), None, None) => unsafe {
                encoder.setBuffer_offset_atIndex(
                    Some(value.argument()),
                    group.buffer_offset(mapping.binding, *offset) as usize,
                    slot as usize,
                );
            },
            // SAFETY: the slot comes from the pipeline's validated ABI, whose compiled function
            // takes a texture at that index.
            (NativeBindingResource::Texture(value), None, Some(slot), None) => unsafe {
                encoder.setTexture_atIndex(Some(value.argument()), slot as usize);
            },
            // SAFETY: the slot comes from the pipeline's validated ABI, whose compiled function
            // takes a sampler at that index.
            (NativeBindingResource::Sampler(value), None, None, Some(slot)) => unsafe {
                encoder.setSamplerState_atIndex(Some(value), slot as usize);
            },
            _ => return Err(abi_resource_mismatch(abi, mapping.group, mapping.binding)),
        }
    }
    let sizes = sizes_data(abi, groups)?;
    if let Some(slot) = abi.extension.sizes_buffer_slot {
        let pointer = NonNull::new(sizes.as_ptr().cast_mut())
            .expect("sizes metadata is nonempty")
            .cast::<c_void>();
        // SAFETY: the pointer covers `sizes`, `sizes.len() * 4` bytes that Metal copies before the
        // call returns, at the ABI's sizes-buffer slot.
        unsafe {
            encoder.setBytes_length_atIndex(pointer, sizes.len() * 4, slot as usize);
        }
    }
    if let Some(slot) = abi.extension.immediates_buffer_slot {
        if immediate_data.len()
            != abi
                .extension
                .immediate_data_size
                .expect("validated Metal ABI") as usize
        {
            return Err(immediate_size_error(abi, immediate_data.len()));
        }
        let pointer = NonNull::new(immediate_data.as_ptr().cast_mut())
            .expect("immediate ABI is nonzero")
            .cast::<c_void>();
        // SAFETY: the pointer covers `immediate_data`, whose length Metal copies before the call
        // returns, at the ABI's immediates slot.
        unsafe {
            encoder.setBytes_length_atIndex(pointer, immediate_data.len(), slot as usize);
        }
    } else if !immediate_data.is_empty() {
        return Err(immediate_size_error(abi, immediate_data.len()));
    }
    for (index, length) in abi
        .extension
        .threadgroup_memory_lengths
        .iter()
        .copied()
        .enumerate()
    {
        // SAFETY: ABI validation keeps the entries at most 31 and their total within the entry's
        // threadgroup memory size.
        unsafe {
            encoder.setThreadgroupMemoryLength_atIndex(length as usize, index);
        }
    }
    Ok(())
}

fn sizes_data(
    abi: &ShaderAbiEntry<MetalEntryPointExtension>,
    groups: &[Option<BoundGroup>],
) -> RhiResult<Vec<u32>> {
    abi.extension
        .sized_bindings
        .iter()
        .map(|sized| {
            if !abi.extension.binds(sized.group, sized.binding) {
                return Ok(0);
            }
            let group = required_group(groups, sized.group);
            match &group.entry(sized.binding).resource {
                NativeBindingResource::Buffer { size, .. } => {
                    u32::try_from(*size).map_err(|_| RhiError::InvalidDescriptor {
                        object: "bind group command",
                        reason: format!(
                            "sized binding ({}, {}) exceeds Metal's u32 size ABI",
                            sized.group, sized.binding
                        ),
                    })
                }
                _ => Err(abi_resource_mismatch(abi, sized.group, sized.binding)),
            }
        })
        .collect()
}

fn required_group(groups: &[Option<BoundGroup>], group: u32) -> &BoundGroup {
    groups
        .get(group as usize)
        .and_then(Option::as_ref)
        .expect("core validation requires shader bind groups")
}

fn abi_resource_mismatch(
    abi: &ShaderAbiEntry<MetalEntryPointExtension>,
    group: u32,
    binding: u32,
) -> RhiError {
    RhiError::ShaderRejected {
        reason: format!(
            "entry point '{}' Metal ABI disagrees with resource class at ({group}, {binding})",
            abi.extension.logical_entry_point
        ),
    }
}

fn immediate_size_error(abi: &ShaderAbiEntry<MetalEntryPointExtension>, actual: usize) -> RhiError {
    RhiError::InvalidDescriptor {
        object: "immediate data",
        reason: format!(
            "entry point '{}' expects {:?} immediate bytes, state has {actual}",
            abi.extension.logical_entry_point, abi.extension.immediate_data_size
        ),
    }
}

pub(crate) fn write_immediate_data(data: &mut Vec<u8>, offset: u32, source: &[u8]) {
    let offset = offset as usize;
    let end = offset
        .checked_add(source.len())
        .expect("core validation bounds immediate data writes");
    data.resize(data.len().max(end), 0);
    data[offset..end].copy_from_slice(source);
}

#[cfg(test)]
#[path = "../tests/macos/bindings/mod.rs"]
mod tests;
