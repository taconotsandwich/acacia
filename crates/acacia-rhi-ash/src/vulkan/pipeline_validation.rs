use std::collections::{BTreeMap, BTreeSet};

use acacia_rhi::{
    BindGroupLayoutDescriptor, BindingType, BufferBindingType, DescriptorValidationError, GraphicsCapabilities,
    PipelineConstant, PipelineConstantValue, RhiError, RhiResult, SamplerBindingType, ShaderBindingArray,
    ShaderBindingType, ShaderEntryPointId, ShaderStage, ShaderStages, ShaderTextureClass, TextureSampleType,
    validation::ShaderBindingRequirement,
};
use ash::vk;

use crate::AshShaderError;

use super::shader_reflection::{NativeShaderEntry, ShaderBinding, ShaderBindingKey, ShaderSamplingPair};

#[derive(Clone, Copy)]
struct MergedBinding {
    binding: ShaderBinding,
    visibility: ShaderStages,
}

#[derive(Default)]
struct DescriptorCounts {
    samplers: [u64; 3],
    sampled_images: [u64; 3],
    storage_images: [u64; 3],
    uniform_buffers: [u64; 3],
    storage_buffers: [u64; 3],
    set_samplers: u64,
    set_sampled_images: u64,
    set_storage_images: u64,
    set_uniform_buffers: u64,
    set_storage_buffers: u64,
}

pub(super) fn prepare_shader_stage(
    object: &'static str,
    entries: &[NativeShaderEntry],
    id: ShaderEntryPointId,
    expected_stage: ShaderStage,
    constants: &[PipelineConstant],
) -> RhiResult<NativeShaderEntry> {
    let entry = entries
        .binary_search_by_key(&id, |entry| entry.abi.id)
        .ok()
        .map(|index| &entries[index])
        .ok_or(invalid(
            object,
            DescriptorValidationError::ShaderEntryPointAbsentFromAbi { entry_point: id },
        ))?;
    if entry.abi.stage != expected_stage {
        return Err(invalid(
            object,
            DescriptorValidationError::ShaderEntryPointStageMismatch {
                entry_point: id,
                actual: entry.abi.stage,
                expected: expected_stage,
            },
        ));
    }
    validate_pipeline_constants(object, entry, constants)?;
    for mapping in &entry.abi.extension.bindings {
        if mapping.group != mapping.descriptor_set || mapping.binding != mapping.descriptor_binding {
            return Err(AshShaderError::NonIdentityDescriptorBindingMap {
                symbol: entry.abi.emitted_symbol.clone(),
                group: mapping.group,
                binding: mapping.binding,
                descriptor_set: mapping.descriptor_set,
                descriptor_binding: mapping.descriptor_binding,
            }
            .into_rhi());
        }
    }
    Ok(entry.clone())
}

fn validate_pipeline_constants(
    object: &'static str,
    entry: &NativeShaderEntry,
    constants: &[PipelineConstant],
) -> RhiResult<()> {
    let mut seen = BTreeSet::new();
    for constant in constants {
        if !seen.insert(constant.id) {
            return Err(invalid(
                object,
                DescriptorValidationError::DuplicatePipelineConstant { id: constant.id },
            ));
        }
        let baked = entry
            .abi
            .extension
            .baked_constants
            .binary_search_by_key(&constant.id, |baked| baked.id)
            .ok()
            .map(|index| entry.abi.extension.baked_constants[index])
            .ok_or(invalid(
                object,
                DescriptorValidationError::PipelineConstantAbsentFromAbi { id: constant.id },
            ))?;
        if !constant_values_match(constant.value, baked.value) {
            return Err(invalid(
                object,
                DescriptorValidationError::BakedPipelineConstantValueMismatch { id: constant.id },
            ));
        }
    }
    if let Some(missing) = entry
        .abi
        .extension
        .baked_constants
        .iter()
        .find(|baked| !seen.contains(&baked.id))
    {
        return Err(invalid(
            object,
            DescriptorValidationError::MissingBakedPipelineConstant { id: missing.id },
        ));
    }
    Ok(())
}

pub(super) fn validate_shader_bindings(
    object: &'static str,
    layouts: &[&BindGroupLayoutDescriptor],
    stages: &[(&NativeShaderEntry, ShaderStages)],
) -> RhiResult<Vec<ShaderBindingRequirement>> {
    let mut expected = BTreeMap::new();
    let mut sampling_pairs = Vec::new();
    for (stage, visibility) in stages {
        for binding in &stage.bindings {
            match expected.entry(binding.key) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(MergedBinding {
                        binding: *binding,
                        visibility: *visibility,
                    });
                }
                std::collections::btree_map::Entry::Occupied(mut entry) => {
                    if entry.get().binding.array != binding.array || entry.get().binding.ty != binding.ty {
                        return Err(invalid(
                            object,
                            DescriptorValidationError::ShaderStagesDisagreeOnBinding {
                                group: binding.key.descriptor_set,
                                binding: binding.key.binding,
                            },
                        ));
                    }
                    entry.get_mut().visibility |= *visibility;
                }
            }
        }
        sampling_pairs.extend(stage.sampling_pairs.iter().copied());
    }

    let expected_sets = expected
        .keys()
        .next_back()
        .map_or(0, |key| key.descriptor_set.saturating_add(1));
    if usize::try_from(expected_sets).map_or(true, |required| required > layouts.len()) {
        return Err(invalid(
            object,
            DescriptorValidationError::PipelineBindGroupCountTooSmall {
                actual: layouts.len(),
                required: expected_sets,
            },
        ));
    }

    let mut requirements = Vec::with_capacity(expected.len());
    for (key, expected) in &expected {
        let entry = layout_entry(layouts, *key).ok_or(invalid(
            object,
            DescriptorValidationError::ShaderBindingAbsentFromLayout {
                group: key.descriptor_set,
                binding: key.binding,
            },
        ))?;
        if !entry.visibility.contains(expected.visibility) {
            return Err(invalid(
                object,
                DescriptorValidationError::ShaderBindingVisibilityMismatch {
                    group: key.descriptor_set,
                    binding: key.binding,
                    actual: entry.visibility,
                    required: expected.visibility,
                },
            ));
        }
        let array_matches = match expected.binding.array {
            ShaderBindingArray::None => entry.count.is_none(),
            ShaderBindingArray::Fixed(count) => entry.count == Some(count),
            ShaderBindingArray::Runtime => entry.count.is_some(),
        };
        if !array_matches {
            return Err(invalid(
                object,
                DescriptorValidationError::ShaderBindingArrayCountMismatch {
                    group: key.descriptor_set,
                    binding: key.binding,
                    layout_count: entry.count,
                    shader_array: expected.binding.array,
                },
            ));
        }
        let minimum_buffer_size = validate_binding_type(object, *key, expected.binding.ty, entry.ty)?;
        requirements.push(ShaderBindingRequirement {
            group: key.descriptor_set,
            binding: key.binding,
            minimum_buffer_size,
        });
    }
    validate_sampling_pairs(object, layouts, &sampling_pairs)?;
    Ok(requirements)
}

pub(super) fn validate_immediate_size(
    object: &'static str,
    requested: u32,
    capabilities: &GraphicsCapabilities,
    stages: &[(&NativeShaderEntry, ShaderStages)],
) -> RhiResult<ShaderStages> {
    if !requested.is_multiple_of(acacia_rhi::IMMEDIATE_DATA_ALIGNMENT) {
        return Err(invalid(
            object,
            DescriptorValidationError::ImmediateDataSizeMisaligned {
                size: requested,
                alignment: acacia_rhi::IMMEDIATE_DATA_ALIGNMENT,
            },
        ));
    }
    let mut expected = None;
    let mut visibility = ShaderStages::empty();
    for (entry, stage) in stages {
        let Some(required) = entry.abi.extension.push_constant_size else {
            continue;
        };
        if let Some(first) = expected
            && first != required
        {
            return Err(invalid(
                object,
                DescriptorValidationError::IncompatibleStageImmediateDataSizes {
                    first,
                    second: required,
                },
            ));
        }
        expected = Some(required);
        visibility |= *stage;
    }
    let expected = expected.unwrap_or(0);
    if requested != expected {
        return Err(invalid(
            object,
            DescriptorValidationError::ImmediateDataSizeMismatch {
                actual: requested as usize,
                expected,
            },
        ));
    }
    if requested > capabilities.limits.max_immediate_data_size {
        return Err(RhiError::LimitExceeded {
            name: "max_immediate_data_size",
            required: u64::from(requested),
            supported: u64::from(capabilities.limits.max_immediate_data_size),
        });
    }
    Ok(visibility)
}

pub(super) fn validate_vulkan_descriptor_limits(
    layouts: &[&BindGroupLayoutDescriptor],
    limits: &vk::PhysicalDeviceLimits,
    fragment_color_attachments: u64,
) -> RhiResult<()> {
    let mut counts = DescriptorCounts::default();
    for entry in layouts.iter().flat_map(|layout| &layout.entries) {
        let count = u64::from(entry.count.unwrap_or(1));
        let (stages, set) = match entry.ty {
            BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                ..
            } => (&mut counts.uniform_buffers, &mut counts.set_uniform_buffers),
            BindingType::Buffer { .. } => (&mut counts.storage_buffers, &mut counts.set_storage_buffers),
            BindingType::Sampler(_) => (&mut counts.samplers, &mut counts.set_samplers),
            BindingType::Texture { .. } => (&mut counts.sampled_images, &mut counts.set_sampled_images),
            BindingType::StorageTexture { .. } => (&mut counts.storage_images, &mut counts.set_storage_images),
        };
        add_stages(stages, entry.visibility, count);
        *set = set.saturating_add(count);
    }
    for (name, actual, supported) in [
        (
            "maxPerStageDescriptorSamplers",
            stage_max(counts.samplers),
            limits.max_per_stage_descriptor_samplers,
        ),
        (
            "maxPerStageDescriptorSampledImages",
            stage_max(counts.sampled_images),
            limits.max_per_stage_descriptor_sampled_images,
        ),
        (
            "maxPerStageDescriptorStorageImages",
            stage_max(counts.storage_images),
            limits.max_per_stage_descriptor_storage_images,
        ),
        (
            "maxPerStageDescriptorUniformBuffers",
            stage_max(counts.uniform_buffers),
            limits.max_per_stage_descriptor_uniform_buffers,
        ),
        (
            "maxPerStageDescriptorStorageBuffers",
            stage_max(counts.storage_buffers),
            limits.max_per_stage_descriptor_storage_buffers,
        ),
        (
            "maxDescriptorSetSamplers",
            counts.set_samplers,
            limits.max_descriptor_set_samplers,
        ),
        (
            "maxDescriptorSetSampledImages",
            counts.set_sampled_images,
            limits.max_descriptor_set_sampled_images,
        ),
        (
            "maxDescriptorSetStorageImages",
            counts.set_storage_images,
            limits.max_descriptor_set_storage_images,
        ),
        (
            "maxDescriptorSetUniformBuffers",
            counts.set_uniform_buffers,
            limits.max_descriptor_set_uniform_buffers,
        ),
        (
            "maxDescriptorSetStorageBuffers",
            counts.set_storage_buffers,
            limits.max_descriptor_set_storage_buffers,
        ),
    ] {
        native_limit(name, actual, supported)?;
    }
    let mut stage_resources = (0..3)
        .map(|index| {
            counts.sampled_images[index]
                .saturating_add(counts.storage_images[index])
                .saturating_add(counts.uniform_buffers[index])
                .saturating_add(counts.storage_buffers[index])
        })
        .collect::<Vec<_>>();
    stage_resources[1] = stage_resources[1].saturating_add(fragment_color_attachments);
    native_limit(
        "maxPerStageResources",
        stage_resources.into_iter().max().unwrap_or(0),
        limits.max_per_stage_resources,
    )
}

fn validate_binding_type(
    object: &'static str,
    key: ShaderBindingKey,
    shader: ShaderBindingType,
    layout: BindingType,
) -> RhiResult<Option<u64>> {
    let mismatch = || {
        invalid(
            object,
            DescriptorValidationError::ShaderBindingTypeMismatch {
                group: key.descriptor_set,
                binding: key.binding,
            },
        )
    };
    match (shader, layout) {
        (
            ShaderBindingType::Buffer { ty, minimum_size },
            BindingType::Buffer {
                ty: layout_ty,
                min_binding_size,
                ..
            },
        ) if ty == layout_ty => {
            if let Some(layout_minimum) = min_binding_size
                && layout_minimum < minimum_size
            {
                return Err(invalid(
                    object,
                    DescriptorValidationError::ShaderBindingMinimumSizeTooSmall {
                        group: key.descriptor_set,
                        binding: key.binding,
                        layout_minimum,
                        shader_minimum: minimum_size,
                    },
                ));
            }
            Ok(Some(minimum_size))
        }
        (ShaderBindingType::Sampler { comparison }, BindingType::Sampler(layout_ty))
            if comparison == (layout_ty == SamplerBindingType::Comparison) =>
        {
            Ok(None)
        }
        (
            ShaderBindingType::Texture {
                class,
                view_dimension,
                multisampled,
            },
            BindingType::Texture {
                sample_type,
                view_dimension: layout_dimension,
                multisampled: layout_multisampled,
            },
        ) if class_matches(class, sample_type)
            && view_dimension == layout_dimension
            && multisampled == layout_multisampled =>
        {
            Ok(None)
        }
        (
            ShaderBindingType::StorageTexture {
                access,
                format,
                view_dimension,
            },
            BindingType::StorageTexture {
                access: layout_access,
                format: layout_format,
                view_dimension: layout_dimension,
            },
        ) if access == layout_access && format == layout_format && view_dimension == layout_dimension => Ok(None),
        _ => Err(mismatch()),
    }
}

fn validate_sampling_pairs(
    object: &'static str,
    layouts: &[&BindGroupLayoutDescriptor],
    pairs: &[ShaderSamplingPair],
) -> RhiResult<()> {
    for pair in pairs {
        let Some(texture) = layout_entry(layouts, pair.texture) else {
            continue;
        };
        let Some(sampler) = layout_entry(layouts, pair.sampler) else {
            continue;
        };
        if sampler.ty == BindingType::Sampler(SamplerBindingType::Filtering)
            && !matches!(
                texture.ty,
                BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    ..
                }
            )
        {
            return Err(invalid(
                object,
                DescriptorValidationError::FilteringSamplerPairedWithUnfilterableTexture {
                    sampler_group: pair.sampler.descriptor_set,
                    sampler_binding: pair.sampler.binding,
                    texture_group: pair.texture.descriptor_set,
                    texture_binding: pair.texture.binding,
                },
            ));
        }
    }
    Ok(())
}

fn layout_entry<'a>(
    layouts: &'a [&'a BindGroupLayoutDescriptor],
    key: ShaderBindingKey,
) -> Option<&'a acacia_rhi::BindGroupLayoutEntry> {
    layouts
        .get(usize::try_from(key.descriptor_set).ok()?)?
        .entries
        .iter()
        .find(|entry| entry.binding == key.binding)
}

fn add_stages(destination: &mut [u64; 3], visibility: ShaderStages, count: u64) {
    for (index, stage) in [ShaderStages::VERTEX, ShaderStages::FRAGMENT, ShaderStages::COMPUTE]
        .into_iter()
        .enumerate()
    {
        if visibility.contains(stage) {
            destination[index] = destination[index].saturating_add(count);
        }
    }
}

fn stage_max(values: [u64; 3]) -> u64 {
    values.into_iter().max().unwrap_or(0)
}

fn native_limit(name: &'static str, actual: u64, supported: u32) -> RhiResult<()> {
    if actual > u64::from(supported) {
        Err(RhiError::LimitExceeded {
            name,
            required: actual,
            supported: u64::from(supported),
        })
    } else {
        Ok(())
    }
}

const fn class_matches(shader: ShaderTextureClass, layout: TextureSampleType) -> bool {
    matches!(
        (shader, layout),
        (ShaderTextureClass::Float, TextureSampleType::Float { .. })
            | (ShaderTextureClass::Sint, TextureSampleType::Sint)
            | (ShaderTextureClass::Uint, TextureSampleType::Uint)
            | (ShaderTextureClass::Depth, TextureSampleType::Depth)
    )
}

fn constant_values_match(left: PipelineConstantValue, right: PipelineConstantValue) -> bool {
    match (left, right) {
        (PipelineConstantValue::Bool(left), PipelineConstantValue::Bool(right)) => left == right,
        (PipelineConstantValue::I32(left), PipelineConstantValue::I32(right)) => left == right,
        (PipelineConstantValue::U32(left), PipelineConstantValue::U32(right)) => left == right,
        (PipelineConstantValue::F16(left), PipelineConstantValue::F16(right)) => left == right,
        (PipelineConstantValue::F32(left), PipelineConstantValue::F32(right)) => left.to_bits() == right.to_bits(),
        _ => false,
    }
}

fn invalid(object: &'static str, reason: DescriptorValidationError) -> RhiError {
    RhiError::InvalidDescriptor { object, reason }
}
