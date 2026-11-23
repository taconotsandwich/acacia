use std::collections::{HashMap, HashSet};

use acacia_render::material::{
    MaterialProperty, MaterialPropertyKind, MaterialSampler, MaterialShaderDescriptor, MaterialTextureBinding,
};
use acacia_rhi::ShaderStages;
use acacia_shader_aot::PreparedVariant;
use acacia_value::Value;

use super::{MaterialShaderCompileError, validate_name, visibility::binding_visibility};

const MATERIAL_UNIFORM_BINDING: u32 = 0;

pub(super) fn compile_properties(
    descriptor: &MaterialShaderDescriptor,
    prepared: &PreparedVariant,
    visibility: &HashMap<u32, ShaderStages>,
    material_group: u32,
) -> Result<(u32, ShaderStages, Vec<MaterialProperty>, HashSet<u32>), MaterialShaderCompileError> {
    let mut names = HashSet::new();
    let mut shader_names = HashSet::new();
    for property in &descriptor.properties {
        let name = property.shader_name();
        validate_name("material shader property", name)?;
        if property.name.trim().is_empty() {
            return Err(MaterialShaderCompileError::EmptyName {
                kind: "material property",
            });
        }
        if descriptor.render.explicit_passes().is_none() && name.starts_with("_acacia_") {
            return Err(MaterialShaderCompileError::Surface(
                acacia_render::material::MaterialSurfaceError::PropertyClaimsSystemField {
                    property: property.name.clone(),
                },
            ));
        }
        if !shader_names.insert(name) {
            return Err(MaterialShaderCompileError::DuplicateProperty { name: name.to_owned() });
        }
        if !names.insert(property.name()) {
            return Err(MaterialShaderCompileError::DuplicateProperty {
                name: property.name.clone(),
            });
        }
    }

    let numeric = descriptor
        .properties
        .iter()
        .filter(|property| property.kind != MaterialPropertyKind::Texture)
        .collect::<Vec<_>>();
    let uniform = material_uniform(prepared, material_group)?;
    if !numeric.is_empty() && uniform.is_none() {
        return Err(MaterialShaderCompileError::MissingMaterialUniform { material_group });
    }

    let mut compiled = Vec::with_capacity(descriptor.properties.len());
    let mut claimed_fields = HashSet::new();
    let mut claimed_bindings = HashSet::new();
    let mut uniform_size = 0;
    let mut uniform_visibility = ShaderStages::empty();
    let uniform_members: HashMap<String, (u32, naga::Handle<naga::Type>)> = if let Some((ty, binding)) = uniform {
        claimed_bindings.insert(binding);
        uniform_visibility = binding_visibility(visibility, binding, "material uniform")?;
        let mut layouter = naga::proc::Layouter::default();
        layouter
            .update(prepared.module.to_ctx())
            .map_err(MaterialShaderCompileError::MaterialUniformLayout)?;
        uniform_size = layouter[ty].size;
        let naga::TypeInner::Struct { members, .. } = &prepared.module.types[ty].inner else {
            return Err(MaterialShaderCompileError::MaterialUniformNotStruct);
        };
        members
            .iter()
            .map(|member| {
                let name = member
                    .name
                    .clone()
                    .ok_or(MaterialShaderCompileError::UnnamedMaterialUniformField)?;
                Ok((name, (member.offset, member.ty)))
            })
            .collect::<Result<HashMap<_, _>, MaterialShaderCompileError>>()?
    } else {
        HashMap::new()
    };

    for property in &descriptor.properties {
        let default = property
            .resolved_default()
            .map_err(|err| MaterialShaderCompileError::PropertyDefault {
                property: property.name.clone(),
                detail: err.to_string(),
            })?;
        let mut compiled_property =
            match property.kind {
                MaterialPropertyKind::Texture => {
                    let sampler = property.sampler.as_deref().ok_or_else(|| {
                        MaterialShaderCompileError::TextureMissingSampler {
                            property: property.name.clone(),
                        }
                    })?;
                    validate_name("material sampler reference", sampler)?;
                    let binding = sampled_texture_binding(prepared, material_group, property.shader_name())?;
                    let sampler_binding = sampler_binding(prepared, material_group, sampler)?;
                    validate_sampler_declared(descriptor, sampler)?;
                    claimed_bindings.insert(binding);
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
                    let name = property.shader_name();
                    let (offset, ty) = uniform_members
                        .get(name)
                        .copied()
                        .ok_or_else(|| MaterialShaderCompileError::MissingUniformField { name: name.to_owned() })?;
                    validate_uniform_property_type(kind, &property.name, &prepared.module.types[ty].inner)?;
                    claimed_fields.insert(name);
                    MaterialProperty::uniform(property.name.clone(), kind, offset, default)
                }
            };
        compiled_property.shader_name = property.shader_name.clone();
        compiled.push(compiled_property);
    }

    for name in uniform_members.keys() {
        if !name.starts_with('_') && !claimed_fields.contains(name.as_str()) {
            return Err(MaterialShaderCompileError::UndescribedUniformField { name: name.clone() });
        }
    }

    Ok((uniform_size, uniform_visibility, compiled, claimed_bindings))
}

pub(super) fn material_uniform(
    prepared: &PreparedVariant,
    material_group: u32,
) -> Result<Option<(naga::Handle<naga::Type>, u32)>, MaterialShaderCompileError> {
    let mut found = None;
    for (_, variable) in prepared.module.global_variables.iter() {
        let Some(binding) = variable.binding else {
            continue;
        };
        if binding.group != material_group || binding.binding != MATERIAL_UNIFORM_BINDING {
            continue;
        }
        if found.is_some() {
            return Err(MaterialShaderCompileError::DuplicateMaterialUniform);
        }
        if variable.name.as_deref() != Some("material") || variable.space != naga::AddressSpace::Uniform {
            return Err(MaterialShaderCompileError::InvalidMaterialUniformBinding { material_group });
        }
        found = Some((variable.ty, binding.binding));
    }
    Ok(found)
}

fn sampled_texture_binding(
    prepared: &PreparedVariant,
    material_group: u32,
    name: &str,
) -> Result<u32, MaterialShaderCompileError> {
    let (binding, variable) = named_material_binding(prepared, material_group, name)?;
    match (&prepared.module.types[variable.ty].inner, variable.space) {
        (
            naga::TypeInner::Image {
                dim: naga::ImageDimension::D2,
                arrayed: false,
                class:
                    naga::ImageClass::Sampled {
                        kind: naga::ScalarKind::Float,
                        multi: false,
                    },
            },
            naga::AddressSpace::Handle,
        ) if binding > MATERIAL_UNIFORM_BINDING => Ok(binding),
        _ => Err(MaterialShaderCompileError::InvalidTextureBinding {
            name: name.to_owned(),
            material_group,
        }),
    }
}

fn sampler_binding(
    prepared: &PreparedVariant,
    material_group: u32,
    name: &str,
) -> Result<u32, MaterialShaderCompileError> {
    let (binding, variable) = named_material_binding(prepared, material_group, name)?;
    match (&prepared.module.types[variable.ty].inner, variable.space) {
        (naga::TypeInner::Sampler { comparison: false }, naga::AddressSpace::Handle)
            if binding > MATERIAL_UNIFORM_BINDING =>
        {
            Ok(binding)
        }
        _ => Err(MaterialShaderCompileError::InvalidSamplerBinding {
            name: name.to_owned(),
            material_group,
        }),
    }
}

fn named_material_binding<'a>(
    prepared: &'a PreparedVariant,
    material_group: u32,
    name: &str,
) -> Result<(u32, &'a naga::GlobalVariable), MaterialShaderCompileError> {
    prepared
        .module
        .global_variables
        .iter()
        .find_map(|(_, variable)| {
            let binding = variable.binding?;
            (binding.group == material_group && variable.name.as_deref() == Some(name))
                .then_some((binding.binding, variable))
        })
        .ok_or_else(|| MaterialShaderCompileError::MissingMaterialResource {
            material_group,
            name: name.to_owned(),
        })
}

fn validate_sampler_declared(
    descriptor: &MaterialShaderDescriptor,
    sampler: &str,
) -> Result<(), MaterialShaderCompileError> {
    if descriptor.samplers.iter().any(|item| item.name == sampler) {
        Ok(())
    } else {
        Err(MaterialShaderCompileError::UndeclaredSamplerReference {
            sampler: sampler.to_owned(),
        })
    }
}

pub(super) fn compile_samplers(
    descriptor: &MaterialShaderDescriptor,
    prepared: &PreparedVariant,
    visibility: &HashMap<u32, ShaderStages>,
    material_group: u32,
) -> Result<(Vec<MaterialSampler>, HashSet<u32>), MaterialShaderCompileError> {
    let mut names = HashSet::new();
    let referenced = descriptor
        .properties
        .iter()
        .filter_map(|property| {
            (property.kind == MaterialPropertyKind::Texture)
                .then_some(property.sampler.as_deref())
                .flatten()
        })
        .collect::<HashSet<_>>();
    let mut compiled = Vec::with_capacity(descriptor.samplers.len());
    let mut bindings = HashSet::new();
    for sampler in &descriptor.samplers {
        validate_name("material sampler", &sampler.name)?;
        if !names.insert(sampler.name.as_str()) {
            return Err(MaterialShaderCompileError::DuplicateSampler {
                name: sampler.name.clone(),
            });
        }
        if !referenced.contains(sampler.name.as_str()) {
            return Err(MaterialShaderCompileError::UnreferencedSampler {
                name: sampler.name.clone(),
            });
        }
        let binding = sampler_binding(prepared, material_group, &sampler.name)?;
        bindings.insert(binding);
        compiled.push(MaterialSampler {
            name: sampler.name.clone(),
            binding,
            visibility: binding_visibility(visibility, binding, &format!("material sampler '{}'", sampler.name))?,
            state: sampler.state,
        });
    }
    Ok((compiled, bindings))
}

pub(super) fn validate_material_binding_coverage(
    prepared: &PreparedVariant,
    property_bindings: &HashSet<u32>,
    sampler_bindings: &HashSet<u32>,
    visibility: &HashMap<u32, ShaderStages>,
    material_group: u32,
) -> Result<(), MaterialShaderCompileError> {
    for (_, variable) in prepared.module.global_variables.iter() {
        let Some(binding) = variable.binding else {
            continue;
        };
        if binding.group != material_group {
            continue;
        }
        if binding.binding == MATERIAL_UNIFORM_BINDING {
            continue;
        }
        let name = variable.name.as_deref().unwrap_or("<unnamed>");
        if !property_bindings.contains(&binding.binding) && !sampler_bindings.contains(&binding.binding) {
            return Err(MaterialShaderCompileError::UndescribedMaterialResource {
                material_group,
                binding: binding.binding,
                name: name.to_owned(),
            });
        }
        binding_visibility(visibility, binding.binding, &format!("material resource '{name}'"))?;
    }
    Ok(())
}

fn validate_uniform_property_type(
    kind: MaterialPropertyKind,
    name: &str,
    ty: &naga::TypeInner,
) -> Result<(), MaterialShaderCompileError> {
    let valid = match kind {
        MaterialPropertyKind::Float => scalar(ty, naga::ScalarKind::Float),
        MaterialPropertyKind::Vec2 => vector(ty, naga::VectorSize::Bi, naga::ScalarKind::Float),
        MaterialPropertyKind::Vec3 => vector(ty, naga::VectorSize::Tri, naga::ScalarKind::Float),
        MaterialPropertyKind::Vec4 | MaterialPropertyKind::Color => {
            vector(ty, naga::VectorSize::Quad, naga::ScalarKind::Float)
        }
        MaterialPropertyKind::Int => scalar(ty, naga::ScalarKind::Sint),
        MaterialPropertyKind::UInt | MaterialPropertyKind::Bool => scalar(ty, naga::ScalarKind::Uint),
        MaterialPropertyKind::Texture => false,
    };
    if valid {
        Ok(())
    } else {
        Err(MaterialShaderCompileError::PropertyTypeMismatch {
            property: name.to_owned(),
        })
    }
}

pub(super) fn scalar(ty: &naga::TypeInner, kind: naga::ScalarKind) -> bool {
    matches!(ty, naga::TypeInner::Scalar(value) if value.kind == kind && value.width == 4)
}

fn vector(ty: &naga::TypeInner, size: naga::VectorSize, kind: naga::ScalarKind) -> bool {
    matches!(
        ty,
        naga::TypeInner::Vector { size: actual, scalar }
            if *actual == size && scalar.kind == kind && scalar.width == 4
    )
}
