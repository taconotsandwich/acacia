use std::collections::BTreeMap;

use acacia_rhi::{
    BindGroupLayoutDescriptor, BindingType, DescriptorValidationError, RhiError, RhiResult, SamplerBindingType,
    ShaderBindingArray, ShaderBindingType, ShaderStage, ShaderStages, ShaderTextureClass, TextureSampleType,
    validation::ShaderBindingRequirement,
};

use crate::{
    pipeline_shader::PreparedShaderStage,
    shader_reflection::{ShaderBinding, ShaderBindingKey, ShaderSamplingPair},
};

#[derive(Clone, Copy)]
struct MergedBinding {
    binding: ShaderBinding,
    visibility: ShaderStages,
}

pub(crate) fn validate_shader_bindings(
    object: &'static str,
    layouts: &[&BindGroupLayoutDescriptor],
    stages: &[(&PreparedShaderStage, ShaderStage)],
) -> RhiResult<Vec<ShaderBindingRequirement>> {
    let mut expected = BTreeMap::new();
    let mut sampling_pairs = Vec::new();
    for (stage, shader_stage) in stages {
        let visibility = stage_bits(*shader_stage);
        for binding in &stage.interface.bindings {
            match expected.entry(binding.key) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(MergedBinding {
                        binding: *binding,
                        visibility,
                    });
                }
                std::collections::btree_map::Entry::Occupied(mut entry) => {
                    if entry.get().binding.array != binding.array || entry.get().binding.ty != binding.ty {
                        return Err(invalid(
                            object,
                            DescriptorValidationError::ShaderStagesDisagreeOnBinding {
                                group: binding.key.group,
                                binding: binding.key.binding,
                            },
                        ));
                    }
                    entry.get_mut().visibility |= visibility;
                }
            }
        }
        sampling_pairs.extend(stage.interface.sampling_pairs.iter().copied());
    }

    let expected_groups = expected.keys().next_back().map_or(0, |key| key.group.saturating_add(1));
    if usize::try_from(expected_groups).map_or(true, |required| required > layouts.len()) {
        return Err(invalid(
            object,
            DescriptorValidationError::PipelineBindGroupCountTooSmall {
                actual: layouts.len(),
                required: expected_groups,
            },
        ));
    }

    let mut requirements = Vec::with_capacity(expected.len());
    for (key, expected) in &expected {
        let entry = layout_entry(layouts, *key).ok_or(invalid(
            object,
            DescriptorValidationError::ShaderBindingAbsentFromLayout {
                group: key.group,
                binding: key.binding,
            },
        ))?;
        if !entry.visibility.contains(expected.visibility) {
            return Err(invalid(
                object,
                DescriptorValidationError::ShaderBindingVisibilityMismatch {
                    group: key.group,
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
                    group: key.group,
                    binding: key.binding,
                    layout_count: entry.count,
                    shader_array: expected.binding.array,
                },
            ));
        }
        let minimum_buffer_size = validate_binding_type(object, *key, expected.binding.ty, entry.ty)?;
        requirements.push(ShaderBindingRequirement {
            group: key.group,
            binding: key.binding,
            minimum_buffer_size,
        });
    }
    validate_sampling_pairs(object, layouts, &sampling_pairs)?;
    Ok(requirements)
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
                group: key.group,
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
                        group: key.group,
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
                    sampler_group: pair.sampler.group,
                    sampler_binding: pair.sampler.binding,
                    texture_group: pair.texture.group,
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
        .get(usize::try_from(key.group).ok()?)?
        .entries
        .iter()
        .find(|entry| entry.binding == key.binding)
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

const fn stage_bits(stage: ShaderStage) -> ShaderStages {
    match stage {
        ShaderStage::Vertex => ShaderStages::VERTEX,
        ShaderStage::Fragment => ShaderStages::FRAGMENT,
        ShaderStage::Compute => ShaderStages::COMPUTE,
    }
}

fn invalid(object: &'static str, reason: DescriptorValidationError) -> RhiError {
    RhiError::InvalidDescriptor { object, reason }
}

#[cfg(test)]
#[path = "tests/pipeline_bindings/mod.rs"]
mod tests;
