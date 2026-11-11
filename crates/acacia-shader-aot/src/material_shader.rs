use std::collections::{BTreeMap, HashMap, HashSet};

use acacia_material::{
    MATERIAL_SHADER_SCHEMA, MaterialProperty, MaterialPropertyDescriptor, MaterialSampler,
    MaterialShader, MaterialShaderDescriptor,
};
use acacia_rhi::{ShaderStage, ShaderStages};
use sha2::{Digest, Sha256};

use crate::package::{PreparedVariant, prepare_variant};
use crate::{ProjectShaderSource, compose_project_shader, project_shader_abi_digest};

mod passes;
mod visibility;

use passes::compile_passes;
use visibility::{binding_visibility, material_binding_visibilities};

const MATERIAL_GROUP: u32 = 3;
const MATERIAL_UNIFORM_BINDING: u32 = 0;

pub fn compile_material_shader_descriptor(
    descriptor: &MaterialShaderDescriptor,
    shader: &ProjectShaderSource,
    imports: &BTreeMap<String, String>,
) -> Result<MaterialShader, String> {
    validate_descriptor_header(descriptor, shader)?;
    let composed = compose_project_shader(shader, imports)?;
    let prepared = prepare_variant(composed)?;
    validate_reserved_bindings(&prepared)?;
    validate_no_compute_entries(&prepared)?;

    let passes = compile_passes(&descriptor.passes, &prepared)?;
    let visibility = material_binding_visibilities(&prepared, &passes);
    let (uniform_size, uniform_visibility, properties, claimed_bindings) =
        compile_properties(descriptor, &prepared, &visibility)?;
    let (samplers, sampler_bindings) = compile_samplers(descriptor, &prepared, &visibility)?;
    validate_material_binding_coverage(
        &prepared,
        &claimed_bindings,
        &sampler_bindings,
        &visibility,
    )?;
    let abi_digest = project_shader_abi_digest();
    let descriptor_digest = descriptor_digest(descriptor, abi_digest, prepared.interface_digest)?;

    Ok(MaterialShader {
        shader: descriptor.shader,
        abi_digest,
        interface_digest: prepared.interface_digest,
        descriptor_digest,
        uniform_size,
        uniform_visibility,
        properties,
        samplers,
        passes,
    })
}

fn validate_descriptor_header(
    descriptor: &MaterialShaderDescriptor,
    shader: &ProjectShaderSource,
) -> Result<(), String> {
    if descriptor.schema != MATERIAL_SHADER_SCHEMA {
        return Err(format!(
            "material shader: unsupported version {}; expected {MATERIAL_SHADER_SCHEMA}",
            descriptor.schema
        ));
    }
    if descriptor.shader.is_nil() {
        return Err("material shader references a nil WGSL asset".to_string());
    }
    let expected_key = format!("project://{}", descriptor.shader.id());
    if shader.library_key != expected_key {
        return Err(format!(
            "material shader references '{expected_key}', but validation received '{}'",
            shader.library_key
        ));
    }
    Ok(())
}

fn validate_reserved_bindings(prepared: &PreparedVariant) -> Result<(), String> {
    for (_, variable) in prepared.module.global_variables.iter() {
        let Some(binding) = variable.binding else {
            continue;
        };
        if binding.group == MATERIAL_GROUP {
            continue;
        }
        let expected = match (binding.group, binding.binding) {
            (0, 0) => Some(("acacia_camera", naga::AddressSpace::Uniform)),
            (1, 0) => Some((
                "acacia_light_buffer",
                naga::AddressSpace::Storage {
                    access: naga::StorageAccess::LOAD,
                },
            )),
            (2, 0) => Some(("acacia_model", naga::AddressSpace::Uniform)),
            (2, 1) => Some((
                "acacia_instances",
                naga::AddressSpace::Storage {
                    access: naga::StorageAccess::LOAD,
                },
            )),
            _ => None,
        };
        let Some((expected_name, expected_space)) = expected else {
            return Err(format!(
                "binding @group({}) @binding({}) is outside the project material group and is not part of the public Acacia shader ABI",
                binding.group, binding.binding
            ));
        };
        if variable.name.as_deref() != Some(expected_name) || variable.space != expected_space {
            return Err(format!(
                "binding @group({}) @binding({}) must be the public ABI resource '{expected_name}'",
                binding.group, binding.binding
            ));
        }
    }
    Ok(())
}

fn validate_no_compute_entries(prepared: &PreparedVariant) -> Result<(), String> {
    if let Some(entry) = prepared
        .entries
        .iter()
        .find(|entry| entry.stage == ShaderStage::Compute)
    {
        return Err(format!(
            "material shader contains compute entry point '{}'; material passes support vertex and fragment stages only",
            entry.name
        ));
    }
    Ok(())
}

fn compile_properties(
    descriptor: &MaterialShaderDescriptor,
    prepared: &PreparedVariant,
    visibility: &HashMap<u32, ShaderStages>,
) -> Result<(u32, ShaderStages, Vec<MaterialProperty>, HashSet<u32>), String> {
    let mut names = HashSet::new();
    for property in &descriptor.properties {
        validate_name("material property", property.name())?;
        if !names.insert(property.name()) {
            return Err(format!(
                "material property '{}' is declared more than once",
                property.name()
            ));
        }
    }

    let numeric = descriptor
        .properties
        .iter()
        .filter(|property| !matches!(property, MaterialPropertyDescriptor::Texture2d { .. }))
        .collect::<Vec<_>>();
    let uniform = material_uniform(prepared)?;
    if !numeric.is_empty() && uniform.is_none() {
        return Err(
            "numeric material properties require @group(3) @binding(0) var<uniform> material"
                .to_string(),
        );
    }

    let mut compiled = Vec::with_capacity(descriptor.properties.len());
    let mut claimed_fields = HashSet::new();
    let mut claimed_bindings = HashSet::new();
    let mut uniform_size = 0;
    let mut uniform_visibility = ShaderStages::empty();
    let uniform_members: HashMap<String, (u32, naga::Handle<naga::Type>)> =
        if let Some((ty, binding)) = uniform {
            claimed_bindings.insert(binding);
            uniform_visibility = binding_visibility(visibility, binding, "material uniform")?;
            let mut layouter = naga::proc::Layouter::default();
            layouter
                .update(prepared.module.to_ctx())
                .map_err(|error| format!("material uniform layout failed: {error}"))?;
            uniform_size = layouter[ty].size;
            let naga::TypeInner::Struct { members, .. } = &prepared.module.types[ty].inner else {
                return Err("material uniform binding must use a struct type".to_string());
            };
            members
                .iter()
                .map(|member| {
                    let name = member
                        .name
                        .clone()
                        .ok_or_else(|| "material uniform contains an unnamed field".to_string())?;
                    Ok((name, (member.offset, member.ty)))
                })
                .collect::<Result<HashMap<_, _>, String>>()?
        } else {
            HashMap::new()
        };

    for property in &descriptor.properties {
        match property {
            MaterialPropertyDescriptor::Texture2d {
                name,
                sampler,
                color_space,
                default,
            } => {
                validate_name("material sampler reference", sampler)?;
                let binding = sampled_texture_binding(prepared, name)?;
                let sampler_binding = sampler_binding(prepared, sampler)?;
                validate_sampler_declared(descriptor, sampler)?;
                claimed_bindings.insert(binding);
                compiled.push(MaterialProperty::Texture2d {
                    name: name.clone(),
                    binding,
                    sampler_binding,
                    visibility: binding_visibility(
                        visibility,
                        binding,
                        &format!("material texture '{name}'"),
                    )?,
                    color_space: *color_space,
                    default: *default,
                });
            }
            _ => {
                validate_property_default(property)?;
                let name = property.name();
                let (offset, ty) = uniform_members
                    .get(name)
                    .copied()
                    .ok_or_else(|| format!("material uniform has no field named '{name}'"))?;
                validate_uniform_property_type(property, &prepared.module.types[ty].inner)?;
                claimed_fields.insert(name);
                compiled.push(compile_uniform_property(property, offset));
            }
        }
    }

    for name in uniform_members.keys() {
        if !name.starts_with('_') && !claimed_fields.contains(name.as_str()) {
            return Err(format!(
                "material uniform field '{name}' has no property descriptor"
            ));
        }
    }

    Ok((uniform_size, uniform_visibility, compiled, claimed_bindings))
}

fn material_uniform(
    prepared: &PreparedVariant,
) -> Result<Option<(naga::Handle<naga::Type>, u32)>, String> {
    let mut found = None;
    for (_, variable) in prepared.module.global_variables.iter() {
        let Some(binding) = variable.binding else {
            continue;
        };
        if binding.group != MATERIAL_GROUP || binding.binding != MATERIAL_UNIFORM_BINDING {
            continue;
        }
        if found.is_some() {
            return Err("material uniform binding is declared more than once".to_string());
        }
        if variable.name.as_deref() != Some("material")
            || variable.space != naga::AddressSpace::Uniform
        {
            return Err(
                "@group(3) @binding(0) must be var<uniform> material with a struct type"
                    .to_string(),
            );
        }
        found = Some((variable.ty, binding.binding));
    }
    Ok(found)
}

fn sampled_texture_binding(prepared: &PreparedVariant, name: &str) -> Result<u32, String> {
    let (binding, variable) = named_material_binding(prepared, name)?;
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
        _ => Err(format!(
            "material texture property '{name}' must name a non-multisampled texture_2d<f32> in @group(3) above binding 0"
        )),
    }
}

fn sampler_binding(prepared: &PreparedVariant, name: &str) -> Result<u32, String> {
    let (binding, variable) = named_material_binding(prepared, name)?;
    match (&prepared.module.types[variable.ty].inner, variable.space) {
        (naga::TypeInner::Sampler { comparison: false }, naga::AddressSpace::Handle)
            if binding > MATERIAL_UNIFORM_BINDING =>
        {
            Ok(binding)
        }
        _ => Err(format!(
            "material sampler '{name}' must name a non-comparison sampler in @group(3) above binding 0"
        )),
    }
}

fn named_material_binding<'a>(
    prepared: &'a PreparedVariant,
    name: &str,
) -> Result<(u32, &'a naga::GlobalVariable), String> {
    prepared
        .module
        .global_variables
        .iter()
        .find_map(|(_, variable)| {
            let binding = variable.binding?;
            (binding.group == MATERIAL_GROUP && variable.name.as_deref() == Some(name))
                .then_some((binding.binding, variable))
        })
        .ok_or_else(|| format!("shader has no @group(3) resource named '{name}'"))
}

fn validate_sampler_declared(
    descriptor: &MaterialShaderDescriptor,
    sampler: &str,
) -> Result<(), String> {
    if descriptor.samplers.iter().any(|item| item.name == sampler) {
        Ok(())
    } else {
        Err(format!(
            "material texture references undeclared sampler '{sampler}'"
        ))
    }
}

fn compile_samplers(
    descriptor: &MaterialShaderDescriptor,
    prepared: &PreparedVariant,
    visibility: &HashMap<u32, ShaderStages>,
) -> Result<(Vec<MaterialSampler>, HashSet<u32>), String> {
    let mut names = HashSet::new();
    let referenced = descriptor
        .properties
        .iter()
        .filter_map(|property| match property {
            MaterialPropertyDescriptor::Texture2d { sampler, .. } => Some(sampler.as_str()),
            _ => None,
        })
        .collect::<HashSet<_>>();
    let mut compiled = Vec::with_capacity(descriptor.samplers.len());
    let mut bindings = HashSet::new();
    for sampler in &descriptor.samplers {
        validate_name("material sampler", &sampler.name)?;
        if !names.insert(sampler.name.as_str()) {
            return Err(format!(
                "material sampler '{}' is declared more than once",
                sampler.name
            ));
        }
        if !referenced.contains(sampler.name.as_str()) {
            return Err(format!(
                "material sampler '{}' is not referenced by a texture property",
                sampler.name
            ));
        }
        let binding = sampler_binding(prepared, &sampler.name)?;
        bindings.insert(binding);
        compiled.push(MaterialSampler {
            name: sampler.name.clone(),
            binding,
            visibility: binding_visibility(
                visibility,
                binding,
                &format!("material sampler '{}'", sampler.name),
            )?,
            state: sampler.state,
        });
    }
    Ok((compiled, bindings))
}

fn validate_material_binding_coverage(
    prepared: &PreparedVariant,
    property_bindings: &HashSet<u32>,
    sampler_bindings: &HashSet<u32>,
    visibility: &HashMap<u32, ShaderStages>,
) -> Result<(), String> {
    for (_, variable) in prepared.module.global_variables.iter() {
        let Some(binding) = variable.binding else {
            continue;
        };
        if binding.group != MATERIAL_GROUP {
            continue;
        }
        if binding.binding == MATERIAL_UNIFORM_BINDING {
            continue;
        }
        let name = variable.name.as_deref().unwrap_or("<unnamed>");
        if !property_bindings.contains(&binding.binding)
            && !sampler_bindings.contains(&binding.binding)
        {
            return Err(format!(
                "@group(3) @binding({}) resource '{name}' has no property or sampler descriptor",
                binding.binding
            ));
        }
        binding_visibility(
            visibility,
            binding.binding,
            &format!("material resource '{name}'"),
        )?;
    }
    Ok(())
}

fn validate_uniform_property_type(
    property: &MaterialPropertyDescriptor,
    ty: &naga::TypeInner,
) -> Result<(), String> {
    let valid = match property {
        MaterialPropertyDescriptor::Float { .. } => scalar(ty, naga::ScalarKind::Float),
        MaterialPropertyDescriptor::Vec2 { .. } => {
            vector(ty, naga::VectorSize::Bi, naga::ScalarKind::Float)
        }
        MaterialPropertyDescriptor::Vec3 { .. } => {
            vector(ty, naga::VectorSize::Tri, naga::ScalarKind::Float)
        }
        MaterialPropertyDescriptor::Vec4 { .. } | MaterialPropertyDescriptor::Color { .. } => {
            vector(ty, naga::VectorSize::Quad, naga::ScalarKind::Float)
        }
        MaterialPropertyDescriptor::Sint { .. } => scalar(ty, naga::ScalarKind::Sint),
        MaterialPropertyDescriptor::Uint { .. } | MaterialPropertyDescriptor::Bool { .. } => {
            scalar(ty, naga::ScalarKind::Uint)
        }
        MaterialPropertyDescriptor::Texture2d { .. } => false,
    };
    if valid {
        Ok(())
    } else {
        Err(format!(
            "material property '{}' does not match its WGSL uniform field type",
            property.name()
        ))
    }
}

fn scalar(ty: &naga::TypeInner, kind: naga::ScalarKind) -> bool {
    matches!(ty, naga::TypeInner::Scalar(value) if value.kind == kind && value.width == 4)
}

fn vector(ty: &naga::TypeInner, size: naga::VectorSize, kind: naga::ScalarKind) -> bool {
    matches!(
        ty,
        naga::TypeInner::Vector { size: actual, scalar }
            if *actual == size && scalar.kind == kind && scalar.width == 4
    )
}

fn validate_property_default(property: &MaterialPropertyDescriptor) -> Result<(), String> {
    let finite = match property {
        MaterialPropertyDescriptor::Float { default, .. } => default.is_finite(),
        MaterialPropertyDescriptor::Vec2 { default, .. } => default.iter().all(|v| v.is_finite()),
        MaterialPropertyDescriptor::Vec3 { default, .. } => default.iter().all(|v| v.is_finite()),
        MaterialPropertyDescriptor::Vec4 { default, .. }
        | MaterialPropertyDescriptor::Color { default, .. } => {
            default.iter().all(|v| v.is_finite())
        }
        MaterialPropertyDescriptor::Sint { .. }
        | MaterialPropertyDescriptor::Uint { .. }
        | MaterialPropertyDescriptor::Bool { .. }
        | MaterialPropertyDescriptor::Texture2d { .. } => true,
    };
    if finite {
        Ok(())
    } else {
        Err(format!(
            "material property '{}' has a non-finite default value",
            property.name()
        ))
    }
}

fn compile_uniform_property(
    property: &MaterialPropertyDescriptor,
    offset: u32,
) -> MaterialProperty {
    match property {
        MaterialPropertyDescriptor::Float { name, default } => MaterialProperty::Float {
            name: name.clone(),
            offset,
            default: *default,
        },
        MaterialPropertyDescriptor::Vec2 { name, default } => MaterialProperty::Vec2 {
            name: name.clone(),
            offset,
            default: *default,
        },
        MaterialPropertyDescriptor::Vec3 { name, default } => MaterialProperty::Vec3 {
            name: name.clone(),
            offset,
            default: *default,
        },
        MaterialPropertyDescriptor::Vec4 { name, default } => MaterialProperty::Vec4 {
            name: name.clone(),
            offset,
            default: *default,
        },
        MaterialPropertyDescriptor::Color { name, default } => MaterialProperty::Color {
            name: name.clone(),
            offset,
            default: *default,
        },
        MaterialPropertyDescriptor::Sint { name, default } => MaterialProperty::Sint {
            name: name.clone(),
            offset,
            default: *default,
        },
        MaterialPropertyDescriptor::Uint { name, default } => MaterialProperty::Uint {
            name: name.clone(),
            offset,
            default: *default,
        },
        MaterialPropertyDescriptor::Bool { name, default } => MaterialProperty::Bool {
            name: name.clone(),
            offset,
            default: *default,
        },
        MaterialPropertyDescriptor::Texture2d { .. } => {
            unreachable!("texture properties are compiled separately")
        }
    }
}

fn validate_name(kind: &str, name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err(format!("{kind} name must not be empty"));
    };
    if !(first == '_' || first.is_ascii_alphabetic())
        || !chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
    {
        return Err(format!("{kind} name '{name}' must be a WGSL identifier"));
    }
    Ok(())
}

fn descriptor_digest(
    descriptor: &MaterialShaderDescriptor,
    abi_digest: [u8; 32],
    interface_digest: [u8; 32],
) -> Result<[u8; 32], String> {
    let encoded = serde_json::to_vec(descriptor)
        .map_err(|error| format!("material shader descriptor serialization failed: {error}"))?;
    let mut hasher = Sha256::new();
    hash_field(&mut hasher, b"acacia-material-shader-descriptor-v1");
    hash_field(&mut hasher, &abi_digest);
    hash_field(&mut hasher, &interface_digest);
    hash_field(&mut hasher, &encoded);
    let mut digest: [u8; 32] = hasher.finalize().into();
    if digest == [0; 32] {
        digest[0] = 1;
    }
    Ok(digest)
}

fn hash_field(hasher: &mut Sha256, value: &[u8]) {
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value);
}

#[cfg(test)]
#[path = "tests/material_shader/mod.rs"]
mod tests;
