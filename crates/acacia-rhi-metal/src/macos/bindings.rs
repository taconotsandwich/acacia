use std::{collections::HashMap, ffi::c_void, ptr::NonNull};

use acacia_rhi::{
    validation::{BoundBufferSizes, ShaderBindingRequirement},
    BindGroupLayoutHandle, RhiError, RhiResult, ShaderStage, IMMEDIATE_DATA_ALIGNMENT,
};
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLComputeCommandEncoder, MTLRenderCommandEncoder};

use crate::MetalEntryPointAbi;

use super::resources::{NativeBindGroup, NativeBindingResource};

#[derive(Clone)]
pub(crate) struct BoundGroup {
    group: NativeBindGroup,
    dynamic_offsets: HashMap<u32, u64>,
}

impl BoundGroup {
    pub(crate) fn new(group: NativeBindGroup, dynamic_offsets: &[u32]) -> RhiResult<Self> {
        if group.dynamic_bindings.len() != dynamic_offsets.len() {
            return Err(RhiError::InvalidDescriptor {
                object: "bind group command",
                reason: format!(
                    "expected {} dynamic offsets, received {}",
                    group.dynamic_bindings.len(),
                    dynamic_offsets.len()
                ),
            });
        }
        let mut resolved = HashMap::with_capacity(group.dynamic_bindings.len());
        for (binding, offset) in group.dynamic_bindings.iter().zip(dynamic_offsets) {
            let offset = u64::from(*offset);
            if binding.alignment == 0 || !offset.is_multiple_of(binding.alignment) {
                return Err(RhiError::InvalidDescriptor {
                    object: "bind group command",
                    reason: format!(
                        "dynamic offset for binding {} is not {}-byte aligned",
                        binding.binding, binding.alignment
                    ),
                });
            }
            if binding
                .base_offset
                .checked_add(offset)
                .and_then(|value| value.checked_add(binding.binding_size))
                .is_none_or(|end| end > binding.buffer_size)
            {
                return Err(RhiError::InvalidDescriptor {
                    object: "bind group command",
                    reason: format!(
                        "dynamic offset moves binding {} out of bounds",
                        binding.binding
                    ),
                });
            }
            resolved.insert(binding.binding, offset);
        }
        Ok(Self {
            group,
            dynamic_offsets: resolved,
        })
    }

    fn layout(&self) -> BindGroupLayoutHandle {
        self.group.layout
    }

    fn buffer_sizes(&self) -> &[BoundBufferSizes] {
        &self.group.buffer_sizes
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

// The two rules below were enforced by acacia-rhi-wgpu only; this backend
// bound whatever the shader happened to read and bounded immediate writes by
// the device limit alone. They now agree.

pub(crate) fn validate_bound_groups(
    bind_group_layouts: &[BindGroupLayoutHandle],
    binding_requirements: &[ShaderBindingRequirement],
    groups: &[Option<BoundGroup>],
) -> RhiResult<()> {
    for (index, expected) in bind_group_layouts.iter().enumerate() {
        let group = groups
            .get(index)
            .and_then(Option::as_ref)
            .ok_or_else(|| bound_group_error(format!("bind group {index} is not set")))?;
        if group.layout() != *expected {
            return Err(bound_group_error(format!(
                "bind group {index} was created from a different layout"
            )));
        }
    }
    for requirement in binding_requirements {
        let group = groups
            .get(requirement.group as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| bound_group_error("required shader bind group is not set"))?;
        let Some(minimum) = requirement.minimum_buffer_size else {
            continue;
        };
        let sizes = group
            .buffer_sizes()
            .iter()
            .find(|bound| bound.binding == requirement.binding)
            .ok_or_else(|| bound_group_error("required shader buffer binding is absent"))?;
        if sizes.sizes.iter().any(|size| *size < minimum) {
            return Err(bound_group_error(format!(
                "buffer binding {}:{} is smaller than the shader requires",
                requirement.group, requirement.binding
            )));
        }
    }
    Ok(())
}

pub(crate) fn validate_immediate_range(total: u32, offset: u32, length: usize) -> RhiResult<()> {
    let length = u32::try_from(length).map_err(|_| RhiError::InvalidDescriptor {
        object: "immediate data",
        reason: "immediate data is too large".to_string(),
    })?;
    if length == 0
        || !offset.is_multiple_of(IMMEDIATE_DATA_ALIGNMENT)
        || !length.is_multiple_of(IMMEDIATE_DATA_ALIGNMENT)
        || offset.checked_add(length).is_none_or(|end| end > total)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "immediate data",
            reason: "immediate data range is empty, unaligned, overflowing, or outside the \
                     pipeline layout"
                .to_string(),
        });
    }
    Ok(())
}

fn bound_group_error(reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object: "draw command",
        reason: reason.into(),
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
    use std::sync::Arc;

    use super::*;
    use crate::macos::resources::{NativeBindGroup, NativeBinding};

    fn bound_group(
        layout: BindGroupLayoutHandle,
        buffer_sizes: Vec<BoundBufferSizes>,
    ) -> BoundGroup {
        BoundGroup::new(
            NativeBindGroup {
                layout,
                entries: Arc::from(Vec::<NativeBinding>::new()),
                buffers: Vec::new(),
                dynamic_bindings: Vec::new(),
                buffer_sizes,
            },
            &[],
        )
        .unwrap()
    }

    #[test]
    fn immediate_writes_preserve_unwritten_bytes() {
        let mut data = Vec::new();
        write_immediate_data(&mut data, 12, 4, &[1, 2, 3, 4]).unwrap();
        assert_eq!(data, [0, 0, 0, 0, 1, 2, 3, 4]);
    }

    #[test]
    fn all_declared_bind_group_layouts_must_be_bound_exactly() {
        // wgpu already required every declared bind group layout to be bound exactly.
        let first_layout = BindGroupLayoutHandle::from_parts(1, 1).unwrap();
        let second_layout = BindGroupLayoutHandle::from_parts(2, 1).unwrap();
        let other_layout = BindGroupLayoutHandle::from_parts(3, 1).unwrap();
        let first_group = bound_group(first_layout, Vec::new());
        let second_group = bound_group(second_layout, Vec::new());

        validate_bound_groups(
            &[first_layout, second_layout],
            &[],
            &[Some(first_group.clone()), Some(second_group)],
        )
        .unwrap();
        validate_bound_groups(
            &[first_layout, second_layout],
            &[],
            &[Some(first_group.clone())],
        )
        .unwrap_err();
        validate_bound_groups(
            &[first_layout, second_layout],
            &[],
            &[
                Some(first_group),
                Some(bound_group(other_layout, Vec::new())),
            ],
        )
        .unwrap_err();
    }

    #[test]
    fn shader_buffer_bindings_must_meet_minimum_sizes() {
        // wgpu already rejected buffers smaller than the shader's declared minimum.
        let layout = BindGroupLayoutHandle::from_parts(1, 1).unwrap();
        let requirements = [ShaderBindingRequirement {
            group: 0,
            binding: 3,
            minimum_buffer_size: Some(64),
        }];
        let sufficient = bound_group(
            layout,
            vec![BoundBufferSizes {
                binding: 3,
                sizes: vec![64],
            }],
        );

        validate_bound_groups(&[layout], &requirements, &[Some(sufficient)]).unwrap();

        let undersized = bound_group(
            layout,
            vec![BoundBufferSizes {
                binding: 3,
                sizes: vec![63],
            }],
        );
        validate_bound_groups(&[layout], &requirements, &[Some(undersized)]).unwrap_err();
    }

    #[test]
    fn immediate_ranges_must_be_nonempty_aligned_and_pipeline_bounded() {
        // wgpu already rejected empty, unaligned, and out-of-pipeline immediate writes.
        validate_immediate_range(16, 4, 4).unwrap();
        validate_immediate_range(16, 0, 0).unwrap_err();
        validate_immediate_range(16, 2, 4).unwrap_err();
        validate_immediate_range(16, 0, 2).unwrap_err();
        validate_immediate_range(8, 4, 8).unwrap_err();

        let length_above_u32 = usize::try_from(u64::from(u32::MAX) + 1).unwrap();
        validate_immediate_range(u32::MAX, 0, length_above_u32).unwrap_err();
    }
}
