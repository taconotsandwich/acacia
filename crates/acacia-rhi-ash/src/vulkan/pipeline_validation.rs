use std::collections::{BTreeMap, BTreeSet};

use acacia_rhi::{
    BindGroupLayoutDescriptor, BindingType, BufferBindingType, GraphicsCapabilities,
    PipelineConstant, PipelineConstantValue, RhiError, RhiResult, SamplerBindingType,
    ShaderEntryPointId, ShaderStage, ShaderStages, TextureSampleType,
    validation::ShaderBindingRequirement,
};
use ash::vk;

use super::shader_reflection::{
    NativeShaderEntry, ShaderBinding, ShaderBindingArray, ShaderBindingKey, ShaderBindingType,
    ShaderSamplingPair, ShaderTextureClass,
};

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
        .ok_or_else(|| {
            invalid(
                object,
                format!(
                    "logical shader entry point ({}, {}) is absent from the Vulkan artifact ABI",
                    id.namespace(),
                    id.local()
                ),
            )
        })?;
    if entry.abi.stage != expected_stage {
        return Err(invalid(
            object,
            format!(
                "logical shader entry point ({}, {}) is {:?}, not {expected_stage:?}",
                id.namespace(),
                id.local(),
                entry.abi.stage
            ),
        ));
    }
    validate_pipeline_constants(object, entry, constants)?;
    for mapping in &entry.abi.extension.bindings {
        if mapping.group != mapping.descriptor_set || mapping.binding != mapping.descriptor_binding
        {
            return Err(RhiError::ShaderRejected {
                reason: format!(
                    "Vulkan entry point '{}' uses a non-identity descriptor binding map",
                    entry.abi.emitted_symbol
                ),
            });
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
                format!("pipeline constant ID {} is duplicated", constant.id),
            ));
        }
        let baked = entry
            .abi
            .extension
            .baked_constants
            .binary_search_by_key(&constant.id, |baked| baked.id)
            .ok()
            .map(|index| entry.abi.extension.baked_constants[index])
            .ok_or_else(|| {
                invalid(
                    object,
                    format!(
                        "pipeline constant ID {} is absent from the Vulkan artifact ABI",
                        constant.id
                    ),
                )
            })?;
        if !constant_values_match(constant.value, baked.value) {
            return Err(invalid(
                object,
                format!(
                    "pipeline constant ID {} differs from its baked Vulkan value",
                    constant.id
                ),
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
            format!(
                "Vulkan artifact requires baked pipeline constant ID {}",
                missing.id
            ),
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
                    if entry.get().binding.array != binding.array
                        || entry.get().binding.ty != binding.ty
                    {
                        return Err(invalid(
                            object,
                            format!(
                                "shader stages disagree about descriptor binding {}:{}",
                                binding.key.descriptor_set, binding.key.binding
                            ),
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
            format!(
                "pipeline has {} bind groups, but the Vulkan shader ABI references {expected_sets}",
                layouts.len()
            ),
        ));
    }

    let mut requirements = Vec::with_capacity(expected.len());
    for (key, expected) in &expected {
        let entry = layout_entry(layouts, *key).ok_or_else(|| {
            invalid(
                object,
                format!(
                    "Vulkan descriptor binding {}:{} is absent from the pipeline layout",
                    key.descriptor_set, key.binding
                ),
            )
        })?;
        if !entry.visibility.contains(expected.visibility) {
            return Err(invalid(
                object,
                format!(
                    "descriptor binding {}:{} visibility {:?} does not include {:?}",
                    key.descriptor_set, key.binding, entry.visibility, expected.visibility
                ),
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
                format!(
                    "descriptor binding {}:{} array count does not match the shader ABI",
                    key.descriptor_set, key.binding
                ),
            ));
        }
        let minimum_buffer_size =
            validate_binding_type(object, *key, expected.binding.ty, entry.ty)?;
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
            "immediate data size is not four-byte aligned",
        ));
    }
    let mut expected = None;
    let mut visibility = ShaderStages::empty();
    for (entry, stage) in stages {
        let Some(required) = entry.abi.extension.push_constant_size else {
            continue;
        };
        if expected.is_some_and(|expected| expected != required) {
            return Err(invalid(
                object,
                "selected shader stages require incompatible immediate-data sizes",
            ));
        }
        expected = Some(required);
        visibility |= *stage;
    }
    let expected = expected.unwrap_or(0);
    if requested != expected {
        return Err(invalid(
            object,
            format!(
                "immediate data size is {requested}, but selected shader stages require {expected}"
            ),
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
            BindingType::Buffer { .. } => {
                (&mut counts.storage_buffers, &mut counts.set_storage_buffers)
            }
            BindingType::Sampler(_) => (&mut counts.samplers, &mut counts.set_samplers),
            BindingType::Texture { .. } => {
                (&mut counts.sampled_images, &mut counts.set_sampled_images)
            }
            BindingType::StorageTexture { .. } => {
                (&mut counts.storage_images, &mut counts.set_storage_images)
            }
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
            format!(
                "descriptor binding {}:{} type does not match the shader ABI",
                key.descriptor_set, key.binding
            ),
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
            if min_binding_size.is_some_and(|size| size < minimum_size) {
                return Err(invalid(
                    object,
                    format!(
                        "descriptor binding {}:{} minimum size is smaller than the shader ABI requires",
                        key.descriptor_set, key.binding
                    ),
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
        ) if access == layout_access
            && format == layout_format
            && view_dimension == layout_dimension =>
        {
            Ok(None)
        }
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
                format!(
                    "filtering sampler {}:{} is paired with an unfilterable texture {}:{}",
                    pair.sampler.descriptor_set,
                    pair.sampler.binding,
                    pair.texture.descriptor_set,
                    pair.texture.binding
                ),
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
    for (index, stage) in [
        ShaderStages::VERTEX,
        ShaderStages::FRAGMENT,
        ShaderStages::COMPUTE,
    ]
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
        (PipelineConstantValue::F32(left), PipelineConstantValue::F32(right)) => {
            left.to_bits() == right.to_bits()
        }
        _ => false,
    }
}

fn invalid(object: &'static str, reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object,
        reason: reason.into(),
    }
}
