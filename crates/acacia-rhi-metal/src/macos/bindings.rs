use std::{collections::HashMap, ffi::c_void, ptr::NonNull};

use acacia_rhi::{BindingType, RhiError, RhiResult, ShaderStage};
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLBuffer, MTLComputeCommandEncoder, MTLRenderCommandEncoder};

use crate::MetalEntryPointAbi;

use super::resources::{NativeBindGroup, NativeBindingResource};

#[derive(Clone)]
pub(crate) struct BoundGroup {
    group: NativeBindGroup,
    dynamic_offsets: HashMap<u32, u64>,
}

impl BoundGroup {
    pub(crate) fn new(
        group: NativeBindGroup,
        dynamic_offsets: &[u32],
        uniform_alignment: u32,
        storage_alignment: u32,
    ) -> RhiResult<Self> {
        let mut dynamic_entries: Vec<_> = group
            .layout
            .descriptor
            .entries
            .iter()
            .filter_map(|entry| match entry.ty {
                BindingType::Buffer {
                    ty,
                    has_dynamic_offset: true,
                    ..
                } => Some((entry.binding, ty)),
                _ => None,
            })
            .collect();
        dynamic_entries.sort_unstable_by_key(|(binding, _)| *binding);
        if dynamic_entries.len() != dynamic_offsets.len() {
            return Err(RhiError::InvalidDescriptor {
                object: "bind group command",
                reason: format!(
                    "expected {} dynamic offsets, received {}",
                    dynamic_entries.len(),
                    dynamic_offsets.len()
                ),
            });
        }
        let mut resolved = HashMap::with_capacity(dynamic_entries.len());
        for ((binding, ty), offset) in dynamic_entries
            .into_iter()
            .zip(dynamic_offsets.iter().copied())
        {
            let alignment = match ty {
                acacia_rhi::BufferBindingType::Uniform => uniform_alignment,
                acacia_rhi::BufferBindingType::Storage { .. } => storage_alignment,
            };
            if offset % alignment != 0 {
                return Err(RhiError::InvalidDescriptor {
                    object: "bind group command",
                    reason: format!(
                        "dynamic offset for binding {binding} is not {alignment}-byte aligned"
                    ),
                });
            }
            resolved.insert(binding, u64::from(offset));
        }
        for entry in group.entries.iter() {
            if let NativeBindingResource::Buffer {
                value,
                offset,
                size,
            } = &entry.resource
            {
                let dynamic = resolved.get(&entry.binding).copied().unwrap_or(0);
                if offset
                    .checked_add(dynamic)
                    .and_then(|value| value.checked_add(*size))
                    .is_none_or(|end| end > value.length() as u64)
                {
                    return Err(RhiError::InvalidDescriptor {
                        object: "bind group command",
                        reason: format!(
                            "dynamic offset moves binding {} out of bounds",
                            entry.binding
                        ),
                    });
                }
            }
        }
        Ok(Self {
            group,
            dynamic_offsets: resolved,
        })
    }

    fn entry(&self, binding: u32) -> RhiResult<&super::resources::NativeBinding> {
        self.group
            .entries
            .iter()
            .find(|entry| entry.binding == binding)
            .ok_or_else(|| RhiError::InvalidDescriptor {
                object: "bind group command",
                reason: format!("bound group has no binding {binding}"),
            })
    }

    fn buffer_offset(&self, binding: u32, base: u64) -> u64 {
        base + self.dynamic_offsets.get(&binding).copied().unwrap_or(0)
    }
}

pub(crate) fn bind_render_resources(
    encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    abi: &MetalEntryPointAbi,
    groups: &[Option<BoundGroup>],
    immediate_data: &[u8],
) -> RhiResult<()> {
    if !matches!(abi.stage, ShaderStage::Vertex | ShaderStage::Fragment) {
        return Err(RhiError::InvalidDescriptor {
            object: "render pipeline",
            reason: "non-render ABI used by a render encoder".to_string(),
        });
    }
    for mapping in &abi.bindings {
        let group = required_group(groups, mapping.group)?;
        let entry = group.entry(mapping.binding)?;
        match (
            &entry.resource,
            mapping.buffer,
            mapping.texture,
            mapping.sampler,
        ) {
            (NativeBindingResource::Buffer { value, offset, .. }, Some(slot), None, None) => {
                let offset = group.buffer_offset(mapping.binding, *offset) as usize;
                unsafe {
                    match abi.stage {
                        ShaderStage::Vertex => encoder.setVertexBuffer_offset_atIndex(
                            Some(value),
                            offset,
                            slot as usize,
                        ),
                        ShaderStage::Fragment => encoder.setFragmentBuffer_offset_atIndex(
                            Some(value),
                            offset,
                            slot as usize,
                        ),
                        ShaderStage::Compute => unreachable!(),
                    }
                }
            }
            (NativeBindingResource::Texture(value), None, Some(slot), None) => unsafe {
                match abi.stage {
                    ShaderStage::Vertex => {
                        encoder.setVertexTexture_atIndex(Some(value), slot as usize)
                    }
                    ShaderStage::Fragment => {
                        encoder.setFragmentTexture_atIndex(Some(value), slot as usize)
                    }
                    ShaderStage::Compute => unreachable!(),
                }
            },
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
    if let Some(slot) = abi.sizes_buffer_slot {
        let pointer = NonNull::new(sizes.as_ptr().cast_mut())
            .expect("sizes metadata is nonempty")
            .cast::<c_void>();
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
    abi: &MetalEntryPointAbi,
    data: &[u8],
) -> RhiResult<()> {
    let Some(slot) = abi.immediates_buffer_slot else {
        return if data.is_empty() {
            Ok(())
        } else {
            Err(immediate_size_error(abi, data.len()))
        };
    };
    if data.len() != abi.immediate_data_size.expect("validated Metal ABI") as usize {
        return Err(immediate_size_error(abi, data.len()));
    }
    let pointer = NonNull::new(data.as_ptr().cast_mut())
        .expect("immediate ABI is nonzero")
        .cast::<c_void>();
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
    abi: &MetalEntryPointAbi,
    groups: &[Option<BoundGroup>],
    immediate_data: &[u8],
) -> RhiResult<()> {
    if abi.stage != ShaderStage::Compute {
        return Err(RhiError::InvalidDescriptor {
            object: "compute pipeline",
            reason: "non-compute ABI used by a compute encoder".to_string(),
        });
    }
    for mapping in &abi.bindings {
        let group = required_group(groups, mapping.group)?;
        let entry = group.entry(mapping.binding)?;
        match (
            &entry.resource,
            mapping.buffer,
            mapping.texture,
            mapping.sampler,
        ) {
            (NativeBindingResource::Buffer { value, offset, .. }, Some(slot), None, None) => unsafe {
                encoder.setBuffer_offset_atIndex(
                    Some(value),
                    group.buffer_offset(mapping.binding, *offset) as usize,
                    slot as usize,
                );
            },
            (NativeBindingResource::Texture(value), None, Some(slot), None) => unsafe {
                encoder.setTexture_atIndex(Some(value), slot as usize);
            },
            (NativeBindingResource::Sampler(value), None, None, Some(slot)) => unsafe {
                encoder.setSamplerState_atIndex(Some(value), slot as usize);
            },
            _ => return Err(abi_resource_mismatch(abi, mapping.group, mapping.binding)),
        }
    }
    let sizes = sizes_data(abi, groups)?;
    if let Some(slot) = abi.sizes_buffer_slot {
        let pointer = NonNull::new(sizes.as_ptr().cast_mut())
            .expect("sizes metadata is nonempty")
            .cast::<c_void>();
        unsafe {
            encoder.setBytes_length_atIndex(pointer, sizes.len() * 4, slot as usize);
        }
    }
    if let Some(slot) = abi.immediates_buffer_slot {
        if immediate_data.len() != abi.immediate_data_size.expect("validated Metal ABI") as usize {
            return Err(immediate_size_error(abi, immediate_data.len()));
        }
        let pointer = NonNull::new(immediate_data.as_ptr().cast_mut())
            .expect("immediate ABI is nonzero")
            .cast::<c_void>();
        unsafe {
            encoder.setBytes_length_atIndex(pointer, immediate_data.len(), slot as usize);
        }
    } else if !immediate_data.is_empty() {
        return Err(immediate_size_error(abi, immediate_data.len()));
    }
    for (index, length) in abi.threadgroup_memory_lengths.iter().copied().enumerate() {
        unsafe {
            encoder.setThreadgroupMemoryLength_atIndex(length as usize, index);
        }
    }
    Ok(())
}

fn sizes_data(abi: &MetalEntryPointAbi, groups: &[Option<BoundGroup>]) -> RhiResult<Vec<u32>> {
    abi.sized_bindings
        .iter()
        .map(|sized| {
            let group = required_group(groups, sized.group)?;
            match &group.entry(sized.binding)?.resource {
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

fn required_group(groups: &[Option<BoundGroup>], group: u32) -> RhiResult<&BoundGroup> {
    groups
        .get(group as usize)
        .and_then(Option::as_ref)
        .ok_or_else(|| RhiError::InvalidDescriptor {
            object: "draw or dispatch command",
            reason: format!("required bind group {group} is not bound"),
        })
}

fn abi_resource_mismatch(abi: &MetalEntryPointAbi, group: u32, binding: u32) -> RhiError {
    RhiError::ShaderRejected {
        reason: format!(
            "entry point '{}' Metal ABI disagrees with resource class at ({group}, {binding})",
            abi.entry_point
        ),
    }
}

fn immediate_size_error(abi: &MetalEntryPointAbi, actual: usize) -> RhiError {
    RhiError::InvalidDescriptor {
        object: "immediate data",
        reason: format!(
            "entry point '{}' expects {:?} immediate bytes, state has {actual}",
            abi.entry_point, abi.immediate_data_size
        ),
    }
}

pub(crate) fn write_immediate_data(
    data: &mut Vec<u8>,
    maximum_size: u32,
    offset: u32,
    source: &[u8],
) -> RhiResult<()> {
    let end =
        offset
            .checked_add(source.len() as u32)
            .ok_or_else(|| RhiError::InvalidDescriptor {
                object: "immediate data",
                reason: "write range overflowed".to_string(),
            })?;
    if !offset.is_multiple_of(4) || !source.len().is_multiple_of(4) || end > maximum_size {
        return Err(RhiError::InvalidDescriptor {
            object: "immediate data",
            reason: "write must be four-byte aligned and inside the device limit".to_string(),
        });
    }
    data.resize(data.len().max(end as usize), 0);
    data[offset as usize..end as usize].copy_from_slice(source);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn immediate_writes_preserve_unwritten_bytes() {
        let mut data = Vec::new();
        write_immediate_data(&mut data, 12, 4, &[1, 2, 3, 4]).unwrap();
        assert_eq!(data, [0, 0, 0, 0, 1, 2, 3, 4]);
    }
}
