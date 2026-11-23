use std::collections::BTreeMap;

use acacia_render::material::{
    MATERIAL_SHADER_SCHEMA, MaterialPassTag, MaterialShader, MaterialShaderDescriptor, MaterialShaderRender,
};
use acacia_rhi::ShaderStage;
use sha2::{Digest, Sha256};

use acacia_shader_aot::{
    PreparedVariant, ProjectShaderError, ProjectShaderSource, VariantPrepareError, compose_project_shader,
    prepare_variant,
};

use crate::surfaces::material_abi_digest;

mod passes;
mod properties;
mod system_uniforms;
mod visibility;

use passes::{MaterialShaderDomain, compile_passes};
use properties::{compile_properties, compile_samplers, validate_material_binding_coverage};
use visibility::{material_binding_visibilities, surface_binding_visibilities};

/// Why compiling a [`MaterialShaderDescriptor`] against its WGSL source failed.
#[derive(Debug, thiserror::Error)]
pub enum MaterialShaderCompileError {
    #[error("{0}")]
    Surface(acacia_render::material::MaterialSurfaceError),
    #[error("UI materials require explicit passes; pbr and unlit surfaces are 3D only")]
    UISurfaceUnsupported,
    #[error("explicit-pass materials require a shader with authored entry points")]
    PassesOnSurfaceShader,
    #[error("authored materials require a surface shader source")]
    SurfaceShaderRequired,
    #[error("surface materials require a material uniform containing engine-owned system fields")]
    MissingSurfaceUniform,
    #[error("surface material uniform is missing engine-owned field '{name}'")]
    MissingSystemField { name: String },
    #[error("surface system field '{name}' has the wrong WGSL type")]
    WrongSystemFieldType { name: String },
    #[error("material shader: unsupported version {actual}; expected {expected}")]
    UnsupportedSchema { actual: u32, expected: u32 },
    #[error("material shader references a nil WGSL asset")]
    NilShader,
    #[error("material shader references '{expected}', but validation received '{received}'")]
    ShaderKeyMismatch { expected: String, received: String },
    #[error("{0}")]
    ProjectShader(#[from] ProjectShaderError),
    #[error("{0}")]
    PrepareVariant(#[from] VariantPrepareError),
    #[error(
        "material shader contains compute entry point '{entry}'; \
         material passes support vertex and fragment stages only"
    )]
    ComputeEntryUnsupported { entry: String },
    #[error("material shader must declare at least one pass")]
    NoPasses,
    #[error("material shader cannot mix ui passes with 3D render passes")]
    MixedUIAnd3DPasses,
    #[error("material shader cannot mix sprite passes with ui or 3D render passes")]
    MixedSpritePasses,
    #[error("material pass '{name}' is declared more than once")]
    DuplicatePass { name: String },
    #[error("shader has no entry point named '{name}'")]
    MissingEntryPoint { name: String },
    #[error("entry point '{name}' has stage {actual:?}, expected {expected:?}")]
    WrongEntryPointStage {
        name: String,
        actual: ShaderStage,
        expected: ShaderStage,
    },
    #[error("{tag} material pass '{name}' requires a fragment entry point")]
    PassRequiresFragmentEntry { tag: MaterialPassTag, name: String },
    #[error("ui material pass '{name}' cannot enable depth writes")]
    UIPassDepthWriteUnsupported { name: String },
    #[error("sprite material pass '{name}' cannot enable depth writes")]
    SpritePassDepthWriteUnsupported { name: String },
    #[error("transparent material pass '{name}' must select a blend mode")]
    TransparentPassNeedsBlend { name: String },
    #[error("{tag} material pass '{name}' cannot enable color blending")]
    PassCannotBlend { tag: MaterialPassTag, name: String },
    #[error(
        "binding @group({group}) @binding({binding}) is outside the project material group \
         and is not part of the public Acacia shader ABI"
    )]
    BindingOutsideMaterialGroup { group: u32, binding: u32 },
    #[error("binding @group({group}) @binding({binding}) must be the public ABI resource '{expected_name}'")]
    ReservedAbiBindingMismatch {
        group: u32,
        binding: u32,
        expected_name: &'static str,
    },
    #[error("{kind} name must not be empty")]
    EmptyName { kind: &'static str },
    #[error("{kind} name '{name}' must be a WGSL identifier")]
    InvalidIdentifier { kind: &'static str, name: String },
    #[error("material property '{name}' is declared more than once")]
    DuplicateProperty { name: String },
    #[error("numeric material properties require @group({material_group}) @binding(0) var<uniform> material")]
    MissingMaterialUniform { material_group: u32 },
    #[error("material uniform binding is declared more than once")]
    DuplicateMaterialUniform,
    #[error("@group({material_group}) @binding(0) must be var<uniform> material with a struct type")]
    InvalidMaterialUniformBinding { material_group: u32 },
    #[error("material uniform layout failed: {0}")]
    MaterialUniformLayout(#[source] naga::proc::LayoutError),
    #[error("material uniform binding must use a struct type")]
    MaterialUniformNotStruct,
    #[error("material uniform contains an unnamed field")]
    UnnamedMaterialUniformField,
    #[error("material property '{property}': {detail}")]
    PropertyDefault { property: String, detail: String },
    #[error("material texture '{property}' requires a sampler name")]
    TextureMissingSampler { property: String },
    #[error("material texture references undeclared sampler '{sampler}'")]
    UndeclaredSamplerReference { sampler: String },
    #[error("uniform material property '{property}' cannot declare sampler or color_space")]
    UniformPropertyHasTextureFields { property: String },
    #[error("material uniform has no field named '{name}'")]
    MissingUniformField { name: String },
    #[error("material property '{property}' does not match its WGSL uniform field type")]
    PropertyTypeMismatch { property: String },
    #[error("material uniform field '{name}' has no property descriptor")]
    UndescribedUniformField { name: String },
    #[error("shader has no @group({material_group}) resource named '{name}'")]
    MissingMaterialResource { material_group: u32, name: String },
    #[error(
        "material texture property '{name}' must name a non-multisampled texture_2d<f32> \
         in @group({material_group}) above binding 0"
    )]
    InvalidTextureBinding { name: String, material_group: u32 },
    #[error(
        "material sampler '{name}' must name a non-comparison sampler \
         in @group({material_group}) above binding 0"
    )]
    InvalidSamplerBinding { name: String, material_group: u32 },
    #[error("material sampler '{name}' is declared more than once")]
    DuplicateSampler { name: String },
    #[error("material sampler '{name}' is not referenced by a texture property")]
    UnreferencedSampler { name: String },
    #[error("@group({material_group}) @binding({binding}) resource '{name}' has no property or sampler descriptor")]
    UndescribedMaterialResource {
        material_group: u32,
        binding: u32,
        name: String,
    },
    #[error("{label} is not used by any declared material pass")]
    UnusedMaterialResource { label: String },
    #[error("material shader descriptor serialization failed: {0}")]
    SerializeDescriptor(#[source] serde_json::Error),
}

pub(super) fn compile(
    descriptor: &MaterialShaderDescriptor,
    shader: &ProjectShaderSource,
    imports: &BTreeMap<String, String>,
) -> Result<MaterialShader, MaterialShaderCompileError> {
    validate_descriptor_header(descriptor, shader)?;
    let composed = compose_project_shader(shader, imports)?;
    let prepared = prepare_variant(composed)?;
    validate_no_compute_entries(&prepared)?;

    let (domain, render, visibility) = if let Some(declared) = descriptor.render.explicit_passes() {
        if shader.surface.is_some() {
            return Err(MaterialShaderCompileError::PassesOnSurfaceShader);
        }
        let (domain, passes) = compile_passes(declared, &prepared)?;
        let visibility = material_binding_visibilities(&prepared, &passes, domain.material_group());
        (domain, MaterialShaderRender::Passes { passes }, visibility)
    } else {
        if prepared.module.global_variables.iter().any(|(_, variable)| {
            variable.name.as_deref() == Some("acacia_ui")
                && variable
                    .binding
                    .as_ref()
                    .is_some_and(|binding| binding.group == 0 && binding.binding == 0)
        }) {
            return Err(MaterialShaderCompileError::UISurfaceUnsupported);
        }
        let domain = MaterialShaderDomain::Scene3D;
        let render = system_uniforms::compile_render(&descriptor.render, &prepared, domain.material_group())?;
        let visibility = surface_binding_visibilities(&prepared, domain.material_group());
        (domain, render, visibility)
    };
    if shader.surface.is_none() {
        validate_reserved_bindings(&prepared, domain)?;
        if descriptor.render.explicit_passes().is_none() {
            return Err(MaterialShaderCompileError::SurfaceShaderRequired);
        }
    }

    let material_group = domain.material_group();
    let (uniform_size, uniform_visibility, properties, claimed_bindings) =
        compile_properties(descriptor, &prepared, &visibility, material_group)?;
    let (samplers, sampler_bindings) = compile_samplers(descriptor, &prepared, &visibility, material_group)?;
    validate_material_binding_coverage(
        &prepared,
        &claimed_bindings,
        &sampler_bindings,
        &visibility,
        material_group,
    )?;
    let abi_digest = material_abi_digest(shader.surface.as_ref());
    let descriptor_digest = descriptor_digest(descriptor, abi_digest, prepared.interface_digest)?;

    let compiled = MaterialShader {
        schema: MATERIAL_SHADER_SCHEMA,
        shader: descriptor.shader,
        abi_digest,
        interface_digest: prepared.interface_digest,
        descriptor_digest,
        uniform_size,
        uniform_visibility,
        properties,
        samplers,
        render,
    };
    compiled
        .validate_uniform_layout()
        .map_err(MaterialShaderCompileError::Surface)?;
    Ok(compiled)
}

fn validate_descriptor_header(
    descriptor: &MaterialShaderDescriptor,
    shader: &ProjectShaderSource,
) -> Result<(), MaterialShaderCompileError> {
    if descriptor.schema != MATERIAL_SHADER_SCHEMA {
        return Err(MaterialShaderCompileError::UnsupportedSchema {
            actual: descriptor.schema,
            expected: MATERIAL_SHADER_SCHEMA,
        });
    }
    if descriptor.shader.is_nil() {
        return Err(MaterialShaderCompileError::NilShader);
    }
    let expected_key = format!("project://{}", descriptor.shader.id());
    if shader.library_key != expected_key {
        return Err(MaterialShaderCompileError::ShaderKeyMismatch {
            expected: expected_key,
            received: shader.library_key.clone(),
        });
    }
    Ok(())
}

fn validate_reserved_bindings(
    prepared: &PreparedVariant,
    domain: MaterialShaderDomain,
) -> Result<(), MaterialShaderCompileError> {
    let material_group = domain.material_group();
    for (_, variable) in prepared.module.global_variables.iter() {
        let Some(binding) = variable.binding else {
            continue;
        };
        if binding.group == material_group {
            continue;
        }
        let expected = match domain {
            MaterialShaderDomain::Scene3D => match (binding.group, binding.binding) {
                (0, 0) => Some(("acacia_camera", naga::AddressSpace::Uniform)),
                (1, 0) => Some((
                    "acacia_light_buffer",
                    naga::AddressSpace::Storage {
                        access: naga::StorageAccess::LOAD,
                    },
                )),
                (1, 20) => Some(("acacia_atmosphere_transmittance", naga::AddressSpace::Uniform)),
                (2, 1) => Some((
                    "acacia_instances",
                    naga::AddressSpace::Storage {
                        access: naga::StorageAccess::LOAD,
                    },
                )),
                _ => None,
            },
            MaterialShaderDomain::UI => match (binding.group, binding.binding) {
                (0, 0) => Some(("acacia_ui", naga::AddressSpace::Uniform)),
                (0, 1) => Some(("acacia_ui_coverage_texture", naga::AddressSpace::Handle)),
                (0, 2) => Some(("acacia_ui_coverage_sampler", naga::AddressSpace::Handle)),
                _ => None,
            },
            MaterialShaderDomain::Sprite2D => match (binding.group, binding.binding) {
                (0, 0) => Some(("acacia_sprite_view", naga::AddressSpace::Uniform)),
                (1, 0) => Some(("acacia_sprite_texture", naga::AddressSpace::Handle)),
                (1, 1) => Some(("acacia_sprite_sampler", naga::AddressSpace::Handle)),
                _ => None,
            },
        };
        let Some((expected_name, expected_space)) = expected else {
            return Err(MaterialShaderCompileError::BindingOutsideMaterialGroup {
                group: binding.group,
                binding: binding.binding,
            });
        };
        if variable.name.as_deref() != Some(expected_name) || variable.space != expected_space {
            return Err(MaterialShaderCompileError::ReservedAbiBindingMismatch {
                group: binding.group,
                binding: binding.binding,
                expected_name,
            });
        }
    }
    Ok(())
}

fn validate_no_compute_entries(prepared: &PreparedVariant) -> Result<(), MaterialShaderCompileError> {
    if let Some(entry) = prepared
        .entries
        .iter()
        .find(|entry| entry.stage == ShaderStage::Compute)
    {
        return Err(MaterialShaderCompileError::ComputeEntryUnsupported {
            entry: entry.name.clone(),
        });
    }
    Ok(())
}

fn validate_name(kind: &'static str, name: &str) -> Result<(), MaterialShaderCompileError> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err(MaterialShaderCompileError::EmptyName { kind });
    };
    if !(first == '_' || first.is_ascii_alphabetic()) || !chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric()) {
        return Err(MaterialShaderCompileError::InvalidIdentifier {
            kind,
            name: name.to_owned(),
        });
    }
    Ok(())
}

fn descriptor_digest(
    descriptor: &MaterialShaderDescriptor,
    abi_digest: [u8; 32],
    interface_digest: [u8; 32],
) -> Result<[u8; 32], MaterialShaderCompileError> {
    let encoded = serde_json::to_vec(descriptor).map_err(MaterialShaderCompileError::SerializeDescriptor)?;
    let mut hasher = Sha256::new();
    acacia_shader_aot::sha256_hash_field(&mut hasher, b"acacia-material-shader-descriptor");
    acacia_shader_aot::sha256_hash_field(&mut hasher, &abi_digest);
    acacia_shader_aot::sha256_hash_field(&mut hasher, &interface_digest);
    acacia_shader_aot::sha256_hash_field(&mut hasher, &encoded);
    let mut digest: [u8; 32] = hasher.finalize().into();
    if digest == [0; 32] {
        digest[0] = 1;
    }
    Ok(digest)
}

#[cfg(test)]
#[path = "tests/material_shader/mod.rs"]
mod tests;
