use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use acacia_render::material::{
    MATERIAL_SHADER_SCHEMA, MaterialPassPhase, MaterialProperty, MaterialPropertyKind, MaterialSampler, MaterialShader,
    MaterialShaderDescriptor, MaterialTextureBinding,
};
use acacia_rhi::{ShaderStage, ShaderStages};
use acacia_value::Value;
use sha2::{Digest, Sha256};

use acacia_shader_aot::{
    PreparedVariant, ProjectShaderError, ProjectShaderSource, VariantPrepareError, compose_project_shader,
    prepare_variant, project_shader_abi_digest,
};

mod passes;
mod visibility;

use passes::{MaterialShaderDomain, compile_passes};
use visibility::{binding_visibility, material_binding_visibilities};

const MATERIAL_UNIFORM_BINDING: u32 = 0;

/// Why compiling a [`MaterialShaderDescriptor`] against its WGSL source failed.
#[derive(Debug)]
pub enum MaterialShaderCompileError {
    UnsupportedSchema {
        actual: u32,
        expected: u32,
    },
    NilShader,
    ShaderKeyMismatch {
        expected: String,
        received: String,
    },
    ProjectShader(ProjectShaderError),
    PrepareVariant(VariantPrepareError),
    ComputeEntryUnsupported {
        entry: String,
    },
    NoPasses,
    MixedUiAnd3DPasses,
    DuplicatePass {
        name: String,
    },
    MissingEntryPoint {
        name: String,
    },
    WrongEntryPointStage {
        name: String,
        actual: ShaderStage,
        expected: ShaderStage,
    },
    PassRequiresFragmentEntry {
        phase: MaterialPassPhase,
        name: String,
    },
    UiPassDepthWriteUnsupported {
        name: String,
    },
    TransparentPassNeedsBlend {
        name: String,
    },
    PassCannotBlend {
        phase: MaterialPassPhase,
        name: String,
    },
    BindingOutsideMaterialGroup {
        group: u32,
        binding: u32,
    },
    ReservedAbiBindingMismatch {
        group: u32,
        binding: u32,
        expected_name: &'static str,
    },
    EmptyName {
        kind: &'static str,
    },
    InvalidIdentifier {
        kind: &'static str,
        name: String,
    },
    DuplicateProperty {
        name: String,
    },
    MissingMaterialUniform {
        material_group: u32,
    },
    DuplicateMaterialUniform,
    InvalidMaterialUniformBinding {
        material_group: u32,
    },
    MaterialUniformLayout(naga::proc::LayoutError),
    MaterialUniformNotStruct,
    UnnamedMaterialUniformField,
    PropertyDefault {
        property: String,
        detail: String,
    },
    TextureMissingSampler {
        property: String,
    },
    UndeclaredSamplerReference {
        sampler: String,
    },
    UniformPropertyHasTextureFields {
        property: String,
    },
    MissingUniformField {
        name: String,
    },
    PropertyTypeMismatch {
        property: String,
    },
    UndescribedUniformField {
        name: String,
    },
    MissingMaterialResource {
        material_group: u32,
        name: String,
    },
    InvalidTextureBinding {
        name: String,
        material_group: u32,
    },
    InvalidSamplerBinding {
        name: String,
        material_group: u32,
    },
    DuplicateSampler {
        name: String,
    },
    UnreferencedSampler {
        name: String,
    },
    UndescribedMaterialResource {
        material_group: u32,
        binding: u32,
        name: String,
    },
    UnusedMaterialResource {
        label: String,
    },
    SerializeDescriptor(serde_json::Error),
}

impl From<ProjectShaderError> for MaterialShaderCompileError {
    fn from(error: ProjectShaderError) -> Self {
        Self::ProjectShader(error)
    }
}

impl From<VariantPrepareError> for MaterialShaderCompileError {
    fn from(error: VariantPrepareError) -> Self {
        Self::PrepareVariant(error)
    }
}

impl fmt::Display for MaterialShaderCompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSchema { actual, expected } => {
                write!(f, "material shader: unsupported version {actual}; expected {expected}")
            }
            Self::NilShader => f.write_str("material shader references a nil WGSL asset"),
            Self::ShaderKeyMismatch { expected, received } => write!(
                f,
                "material shader references '{expected}', but validation received '{received}'"
            ),
            Self::ProjectShader(source) => fmt::Display::fmt(source, f),
            Self::PrepareVariant(source) => fmt::Display::fmt(source, f),
            Self::ComputeEntryUnsupported { entry } => write!(
                f,
                "material shader contains compute entry point '{entry}'; \
                 material passes support vertex and fragment stages only"
            ),
            Self::NoPasses => f.write_str("material shader must declare at least one pass"),
            Self::MixedUiAnd3DPasses => f.write_str("material shader cannot mix ui passes with 3D render passes"),
            Self::DuplicatePass { name } => write!(f, "material pass '{name}' is declared more than once"),
            Self::MissingEntryPoint { name } => write!(f, "shader has no entry point named '{name}'"),
            Self::WrongEntryPointStage { name, actual, expected } => {
                write!(f, "entry point '{name}' has stage {actual:?}, expected {expected:?}")
            }
            Self::PassRequiresFragmentEntry { phase, name } => {
                write!(f, "{phase:?} material pass '{name}' requires a fragment entry point")
            }
            Self::UiPassDepthWriteUnsupported { name } => {
                write!(f, "ui material pass '{name}' cannot enable depth writes")
            }
            Self::TransparentPassNeedsBlend { name } => {
                write!(f, "transparent material pass '{name}' must select a blend mode")
            }
            Self::PassCannotBlend { phase, name } => {
                write!(f, "{phase:?} material pass '{name}' cannot enable color blending")
            }
            Self::BindingOutsideMaterialGroup { group, binding } => write!(
                f,
                "binding @group({group}) @binding({binding}) is outside the project material group \
                 and is not part of the public Acacia shader ABI"
            ),
            Self::ReservedAbiBindingMismatch {
                group,
                binding,
                expected_name,
            } => write!(
                f,
                "binding @group({group}) @binding({binding}) must be the public ABI resource '{expected_name}'"
            ),
            Self::EmptyName { kind } => write!(f, "{kind} name must not be empty"),
            Self::InvalidIdentifier { kind, name } => write!(f, "{kind} name '{name}' must be a WGSL identifier"),
            Self::DuplicateProperty { name } => write!(f, "material property '{name}' is declared more than once"),
            Self::MissingMaterialUniform { material_group } => write!(
                f,
                "numeric material properties require @group({material_group}) @binding(0) var<uniform> material"
            ),
            Self::DuplicateMaterialUniform => f.write_str("material uniform binding is declared more than once"),
            Self::InvalidMaterialUniformBinding { material_group } => write!(
                f,
                "@group({material_group}) @binding(0) must be var<uniform> material with a struct type"
            ),
            Self::MaterialUniformLayout(source) => write!(f, "material uniform layout failed: {source}"),
            Self::MaterialUniformNotStruct => f.write_str("material uniform binding must use a struct type"),
            Self::UnnamedMaterialUniformField => f.write_str("material uniform contains an unnamed field"),
            Self::PropertyDefault { property, detail } => write!(f, "material property '{property}': {detail}"),
            Self::TextureMissingSampler { property } => {
                write!(f, "material texture '{property}' requires a sampler name")
            }
            Self::UndeclaredSamplerReference { sampler } => {
                write!(f, "material texture references undeclared sampler '{sampler}'")
            }
            Self::UniformPropertyHasTextureFields { property } => write!(
                f,
                "uniform material property '{property}' cannot declare sampler or color_space"
            ),
            Self::MissingUniformField { name } => write!(f, "material uniform has no field named '{name}'"),
            Self::PropertyTypeMismatch { property } => {
                write!(
                    f,
                    "material property '{property}' does not match its WGSL uniform field type"
                )
            }
            Self::UndescribedUniformField { name } => {
                write!(f, "material uniform field '{name}' has no property descriptor")
            }
            Self::MissingMaterialResource { material_group, name } => {
                write!(f, "shader has no @group({material_group}) resource named '{name}'")
            }
            Self::InvalidTextureBinding { name, material_group } => write!(
                f,
                "material texture property '{name}' must name a non-multisampled texture_2d<f32> \
                 in @group({material_group}) above binding 0"
            ),
            Self::InvalidSamplerBinding { name, material_group } => write!(
                f,
                "material sampler '{name}' must name a non-comparison sampler \
                 in @group({material_group}) above binding 0"
            ),
            Self::DuplicateSampler { name } => write!(f, "material sampler '{name}' is declared more than once"),
            Self::UnreferencedSampler { name } => {
                write!(f, "material sampler '{name}' is not referenced by a texture property")
            }
            Self::UndescribedMaterialResource {
                material_group,
                binding,
                name,
            } => write!(
                f,
                "@group({material_group}) @binding({binding}) resource '{name}' has no property or sampler descriptor"
            ),
            Self::UnusedMaterialResource { label } => {
                write!(f, "{label} is not used by any declared material pass")
            }
            Self::SerializeDescriptor(source) => {
                write!(f, "material shader descriptor serialization failed: {source}")
            }
        }
    }
}

impl std::error::Error for MaterialShaderCompileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ProjectShader(source) => Some(source),
            Self::PrepareVariant(source) => Some(source),
            Self::MaterialUniformLayout(source) => Some(source),
            Self::SerializeDescriptor(source) => Some(source),
            _ => None,
        }
    }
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

    let (domain, passes) = compile_passes(&descriptor.passes, &prepared)?;
    let material_group = domain.material_group();
    validate_reserved_bindings(&prepared, domain)?;
    let visibility = material_binding_visibilities(&prepared, &passes, material_group);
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
            MaterialShaderDomain::Ui => match (binding.group, binding.binding) {
                (0, 0) => Some(("acacia_ui", naga::AddressSpace::Uniform)),
                (0, 1) => Some(("acacia_ui_coverage_texture", naga::AddressSpace::Handle)),
                (0, 2) => Some(("acacia_ui_coverage_sampler", naga::AddressSpace::Handle)),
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

fn compile_properties(
    descriptor: &MaterialShaderDescriptor,
    prepared: &PreparedVariant,
    visibility: &HashMap<u32, ShaderStages>,
    material_group: u32,
) -> Result<(u32, ShaderStages, Vec<MaterialProperty>, HashSet<u32>), MaterialShaderCompileError> {
    let mut names = HashSet::new();
    for property in &descriptor.properties {
        validate_name("material property", property.name())?;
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
        match property.kind {
            MaterialPropertyKind::Texture => {
                let sampler =
                    property
                        .sampler
                        .as_deref()
                        .ok_or_else(|| MaterialShaderCompileError::TextureMissingSampler {
                            property: property.name.clone(),
                        })?;
                validate_name("material sampler reference", sampler)?;
                let binding = sampled_texture_binding(prepared, material_group, &property.name)?;
                let sampler_binding = sampler_binding(prepared, material_group, sampler)?;
                validate_sampler_declared(descriptor, sampler)?;
                claimed_bindings.insert(binding);
                let Value::Asset(default_id) = default else {
                    unreachable!("resolved_default guarantees asset shape for Texture");
                };
                compiled.push(MaterialProperty::texture_binding(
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
                ));
            }
            kind => {
                if property.sampler.is_some() || property.color_space.is_some() {
                    return Err(MaterialShaderCompileError::UniformPropertyHasTextureFields {
                        property: property.name.clone(),
                    });
                }
                let name = property.name();
                let (offset, ty) = uniform_members
                    .get(name)
                    .copied()
                    .ok_or_else(|| MaterialShaderCompileError::MissingUniformField { name: name.to_owned() })?;
                validate_uniform_property_type(kind, &property.name, &prepared.module.types[ty].inner)?;
                claimed_fields.insert(name);
                compiled.push(MaterialProperty::uniform(property.name.clone(), kind, offset, default));
            }
        }
    }

    for name in uniform_members.keys() {
        if !name.starts_with('_') && !claimed_fields.contains(name.as_str()) {
            return Err(MaterialShaderCompileError::UndescribedUniformField { name: name.clone() });
        }
    }

    Ok((uniform_size, uniform_visibility, compiled, claimed_bindings))
}

fn material_uniform(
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

fn compile_samplers(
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

fn validate_material_binding_coverage(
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
