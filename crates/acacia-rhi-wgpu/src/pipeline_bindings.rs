use std::collections::BTreeMap;

use acacia_rhi::{
    BindGroupLayoutDescriptor, BindingType, RhiError, RhiResult, SamplerBindingType, ShaderStage,
    ShaderStages, TextureSampleType,
};

use crate::{
    pipeline_shader::PreparedShaderStage,
    shader_reflection::{
        ShaderBinding, ShaderBindingKey, ShaderBindingType, ShaderSamplingPair, ShaderTextureClass,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PipelineBindingRequirement {
    pub(crate) group: u32,
    pub(crate) binding: u32,
    pub(crate) minimum_buffer_size: Option<u64>,
}

#[derive(Clone, Copy)]
struct MergedBinding {
    binding: ShaderBinding,
    visibility: ShaderStages,
}

pub(crate) fn validate_shader_bindings(
    object: &'static str,
    layouts: &[&BindGroupLayoutDescriptor],
    stages: &[(&PreparedShaderStage, ShaderStage)],
) -> RhiResult<Vec<PipelineBindingRequirement>> {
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
                    if entry.get().binding.count != binding.count
                        || entry.get().binding.ty != binding.ty
                    {
                        return Err(invalid(
                            object,
                            format!(
                                "shader stages disagree about physical binding {}:{}",
                                binding.key.group, binding.key.binding
                            ),
                        ));
                    }
                    entry.get_mut().visibility |= visibility;
                }
            }
        }
        sampling_pairs.extend(stage.interface.sampling_pairs.iter().copied());
    }

    let expected_groups = expected
        .keys()
        .next_back()
        .map_or(0, |key| key.group.saturating_add(1));
    if usize::try_from(expected_groups).ok() != Some(layouts.len()) {
        return Err(invalid(
            object,
            format!(
                "pipeline has {} bind groups, but the shader ABI requires {expected_groups}",
                layouts.len()
            ),
        ));
    }

    for (group_index, layout) in layouts.iter().enumerate() {
        let group = u32::try_from(group_index)
            .map_err(|_| invalid(object, "pipeline bind group index exceeds u32"))?;
        let expected_count = expected.keys().filter(|key| key.group == group).count();
        if layout.entries.len() != expected_count {
            return Err(invalid(
                object,
                format!(
                    "physical group {group} has {} layout entries, but the shader ABI requires {expected_count}",
                    layout.entries.len()
                ),
            ));
        }
    }

    let mut requirements = Vec::with_capacity(expected.len());
    for (key, expected) in &expected {
        let entry = layout_entry(layouts, *key).ok_or_else(|| {
            invalid(
                object,
                format!(
                    "shader physical binding {}:{} is absent from the pipeline layout",
                    key.group, key.binding
                ),
            )
        })?;
        if entry.visibility != expected.visibility {
            return Err(invalid(
                object,
                format!(
                    "physical binding {}:{} visibility is {:?}, expected exactly {:?}",
                    key.group, key.binding, entry.visibility, expected.visibility
                ),
            ));
        }
        if entry.count != expected.binding.count {
            return Err(invalid(
                object,
                format!(
                    "physical binding {}:{} array count does not match the shader ABI",
                    key.group, key.binding
                ),
            ));
        }
        let minimum_buffer_size =
            validate_binding_type(object, *key, expected.binding.ty, entry.ty)?;
        requirements.push(PipelineBindingRequirement {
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
            format!(
                "physical binding {}:{} type does not match the shader ABI",
                key.group, key.binding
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
                        "physical binding {}:{} minimum size is smaller than the shader ABI requires",
                        key.group, key.binding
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
                    pair.sampler.group,
                    pair.sampler.binding,
                    pair.texture.group,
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

fn invalid(object: &'static str, reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object,
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use acacia_rhi::{
        BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType,
        SamplerBindingType, ShaderStage, ShaderStages,
    };

    use crate::{
        pipeline_bindings::validate_shader_bindings,
        pipeline_shader::test_shader_stage,
        shader_reflection::{
            ShaderBinding, ShaderBindingKey, ShaderBindingType, ShaderEntryInterface,
        },
    };

    fn stage() -> crate::pipeline_shader::PreparedShaderStage {
        test_shader_stage(ShaderEntryInterface {
            bindings: vec![
                ShaderBinding {
                    key: ShaderBindingKey {
                        group: 0,
                        binding: 2,
                    },
                    count: None,
                    ty: ShaderBindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        minimum_size: 64,
                    },
                },
                ShaderBinding {
                    key: ShaderBindingKey {
                        group: 0,
                        binding: 7,
                    },
                    count: Some(4),
                    ty: ShaderBindingType::Sampler { comparison: false },
                },
            ],
            sampling_pairs: Vec::new(),
            workgroup_size: [0; 3],
        })
    }

    fn layout() -> BindGroupLayoutDescriptor {
        BindGroupLayoutDescriptor {
            label: None,
            entries: vec![
                BindGroupLayoutEntry {
                    binding: 2,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 7,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Sampler(SamplerBindingType::NonFiltering),
                    count: Some(4),
                },
            ],
        }
    }

    #[test]
    fn exact_shader_binding_abi_returns_late_buffer_size_requirements() {
        let stage = stage();
        let layout = layout();
        let requirements = validate_shader_bindings(
            "test pipeline",
            &[&layout],
            &[(&stage, ShaderStage::Compute)],
        )
        .expect("exact ABI is valid");
        assert_eq!(requirements.len(), 2);
        assert_eq!(requirements[0].minimum_buffer_size, Some(64));
    }

    #[test]
    fn shader_binding_abi_rejects_visibility_type_and_count_drift() {
        let stage = stage();
        let mut changed = layout();
        changed.entries[0].visibility = ShaderStages::VERTEX;
        assert!(validate_shader_bindings(
            "test pipeline",
            &[&changed],
            &[(&stage, ShaderStage::Compute)]
        )
        .is_err());

        changed = layout();
        changed.entries[0].ty = BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        assert!(validate_shader_bindings(
            "test pipeline",
            &[&changed],
            &[(&stage, ShaderStage::Compute)]
        )
        .is_err());

        changed = layout();
        changed.entries[1].count = Some(3);
        assert!(validate_shader_bindings(
            "test pipeline",
            &[&changed],
            &[(&stage, ShaderStage::Compute)]
        )
        .is_err());
    }
}
