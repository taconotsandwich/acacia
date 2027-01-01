use std::collections::{HashMap, HashSet};

use acacia_render::material::{
    MaterialProperty, MaterialPropertyKind, MaterialSampler, MaterialShaderDescriptor, MaterialShaderRender,
    MaterialShaderRenderDescriptor, MaterialSystemUniforms, MaterialTextureBinding,
};
use acacia_rhi::ShaderStages;
use acacia_shader::{MATERIAL_ALPHA_CUTOFF_FIELD, MATERIAL_DOUBLE_SIDED_FIELD, MaterialInputs};
use acacia_value::Value;

use super::{MaterialShaderCompileError, visibility::binding_visibility};

const UNDECLARED: &str = "the inputs come from the same descriptor";

/// Where each property of `descriptor` is bound, and the stages that read the
/// uniform struct.
pub(super) fn compile_properties(
    descriptor: &MaterialShaderDescriptor,
    inputs: &MaterialInputs,
    visibility: &HashMap<u32, ShaderStages>,
) -> Result<(ShaderStages, Vec<MaterialProperty>), MaterialShaderCompileError> {
    let uniform_visibility = match inputs.uniform_binding() {
        Some(binding) => binding_visibility(visibility, binding, "material uniform")?,
        None => ShaderStages::empty(),
    };
    let mut names = HashSet::new();
    let mut compiled = Vec::with_capacity(descriptor.properties.len());
    for property in &descriptor.properties {
        if property.name.trim().is_empty() {
            return Err(MaterialShaderCompileError::EmptyName {
                kind: "material property",
            });
        }
        if !names.insert(property.name()) {
            return Err(MaterialShaderCompileError::DuplicateProperty {
                name: property.name.clone(),
            });
        }
        let default = property
            .resolved_default()
            .map_err(|err| MaterialShaderCompileError::PropertyDefault {
                property: property.name.clone(),
                detail: err.to_string(),
            })?;
        let name = property.shader_name();
        let mut compiled_property =
            match property.kind {
                MaterialPropertyKind::Texture => {
                    let sampler = property.sampler.as_deref().ok_or_else(|| {
                        MaterialShaderCompileError::TextureMissingSampler {
                            property: property.name.clone(),
                        }
                    })?;
                    let sampler_binding = inputs.sampler_binding(sampler).ok_or_else(|| {
                        MaterialShaderCompileError::UndeclaredSamplerReference {
                            sampler: sampler.to_owned(),
                        }
                    })?;
                    let binding = inputs.texture_binding(name).expect(UNDECLARED);
                    let Value::Asset(default_id) = default else {
                        unreachable!("resolved_default guarantees asset shape for Texture");
                    };
                    MaterialProperty::texture_binding(
                        property.name.clone(),
                        default_id,
                        MaterialTextureBinding {
                            binding,
                            sampler_binding,
                            visibility: binding_visibility(
                                visibility,
                                binding,
                                &format!("material texture '{}'", property.name),
                            )?,
                            color_space: property.color_space.unwrap_or_default(),
                        },
                    )
                }
                kind => {
                    if property.sampler.is_some() || property.color_space.is_some() {
                        return Err(MaterialShaderCompileError::UniformPropertyHasTextureFields {
                            property: property.name.clone(),
                        });
                    }
                    let offset = inputs.uniform_offset(name).expect(UNDECLARED);
                    MaterialProperty::uniform(property.name.clone(), kind, offset, default)
                }
            };
        compiled_property.shader_name = property.shader_name.clone();
        compiled.push(compiled_property);
    }
    Ok((uniform_visibility, compiled))
}

/// The surface `descriptor` declares, with where the engine's own members are.
pub(super) fn compile_render(
    descriptor: &MaterialShaderRenderDescriptor,
    inputs: &MaterialInputs,
) -> MaterialShaderRender {
    let offset = |name| inputs.uniform_offset(name).expect("a surface has the engine's members");
    let system_uniforms = MaterialSystemUniforms {
        alpha_cutoff_offset: offset(MATERIAL_ALPHA_CUTOFF_FIELD),
        double_sided_offset: offset(MATERIAL_DOUBLE_SIDED_FIELD),
    };
    match descriptor {
        MaterialShaderRenderDescriptor::Pbr { lobes } => MaterialShaderRender::Pbr {
            lobes: *lobes,
            system_uniforms,
        },
        MaterialShaderRenderDescriptor::Unlit => MaterialShaderRender::Unlit { system_uniforms },
        MaterialShaderRenderDescriptor::Passes { .. } => unreachable!("explicit passes are no surface"),
    }
}

pub(super) fn compile_samplers(
    descriptor: &MaterialShaderDescriptor,
    inputs: &MaterialInputs,
    visibility: &HashMap<u32, ShaderStages>,
) -> Result<Vec<MaterialSampler>, MaterialShaderCompileError> {
    let referenced = descriptor
        .properties
        .iter()
        .filter_map(|property| {
            (property.kind == MaterialPropertyKind::Texture)
                .then_some(property.sampler.as_deref())
                .flatten()
        })
        .collect::<HashSet<_>>();
    descriptor
        .samplers
        .iter()
        .map(|sampler| {
            if !referenced.contains(sampler.name.as_str()) {
                return Err(MaterialShaderCompileError::UnreferencedSampler {
                    name: sampler.name.clone(),
                });
            }
            let binding = inputs.sampler_binding(&sampler.name).expect(UNDECLARED);
            Ok(MaterialSampler {
                name: sampler.name.clone(),
                binding,
                visibility: binding_visibility(visibility, binding, &format!("material sampler '{}'", sampler.name))?,
                state: sampler.state,
            })
        })
        .collect()
}
