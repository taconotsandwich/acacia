use std::collections::{BTreeSet, HashSet};

use acacia_gpu::{
    ComputeKernelDescriptor, ComputeShaderMetadata, ComputeStorageBufferLayout, ComputeStorageTextureLayout,
    ComputeTextureLayout, ComputeUniformField, ComputeUniformLayout, ShaderEntryPoint, ShaderOverride, TextureFormat,
};
use acacia_rhi::{PipelineConstantType, ShaderEntryPointId, ShaderStage, ShaderStages, TextureSampleClass};
use acacia_shader::Shader;
use sha2::{Digest, Sha256};

use crate::emit::backends::{WgslParseValidateError, parse_and_validate};
use acacia_shader_groups::CrateRegistry;

pub struct PreparedVariant {
    pub(crate) key: acacia_shader::VariantKey,
    pub(crate) wgsl: String,
    pub module: naga::Module,
    pub(crate) info: naga::valid::ModuleInfo,
    pub interface_digest: [u8; 32],
    pub entries: Vec<ShaderEntryPoint>,
    pub entry_metadata: Vec<EntryMetadata>,
    pub(crate) overrides: Vec<ShaderOverride>,
    pub(crate) immediate_data_size: u32,
    pub(crate) immediate_stages: ShaderStages,
}

pub struct EntryMetadata {
    pub used_bindings: Vec<naga::ResourceBinding>,
    pub(crate) sized_bindings: Vec<naga::ResourceBinding>,
    pub(crate) buffer_binding_requirements: Vec<EntryBufferBindingRequirement>,
    pub(crate) uses_immediate: bool,
    pub(crate) workgroup_size: Option<[u32; 3]>,
    pub(crate) workgroup_memory_size: u32,
}

pub(crate) struct EntryBufferBindingRequirement {
    pub binding: naga::ResourceBinding,
    pub minimum_size: u64,
}

pub(super) fn prepare_variants(registries: &[CrateRegistry]) -> Result<Vec<PreparedVariant>, String> {
    let mut prepared = Vec::new();
    for (crate_name, sets) in registries {
        for set in *sets {
            let variants =
                acacia_shader::validate_variant_set(set).map_err(|error| format!("crate '{crate_name}': {error}"))?;
            for variant in variants {
                prepared.push(prepare_variant(variant).map_err(|error| error.to_string())?);
            }
        }
    }
    prepared.sort_by(|left, right| left.key.cmp(&right.key));
    for pair in prepared.windows(2) {
        if pair[0].key == pair[1].key {
            return Err(format!(
                "duplicate engine shader variant '{}' with defines {:?}",
                pair[0].key.shader, pair[0].key.defines
            ));
        }
    }
    Ok(prepared)
}

pub(super) fn prepare_composed_variants(
    variants: impl IntoIterator<Item = acacia_shader::ComposedVariant>,
) -> Result<Vec<PreparedVariant>, String> {
    let mut prepared = variants
        .into_iter()
        .map(prepare_variant)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    prepared.sort_by(|left, right| left.key.cmp(&right.key));
    for pair in prepared.windows(2) {
        if pair[0].key == pair[1].key {
            return Err(format!(
                "duplicate shader variant '{}' with defines {:?}",
                pair[0].key.shader, pair[0].key.defines
            ));
        }
    }
    Ok(prepared)
}

/// Why preparing a shader variant or reflecting its runtime [`Shader`] asset failed.
#[derive(Debug, thiserror::Error)]
pub enum VariantPrepareError {
    #[error("{diagnostic}")]
    WgslParse {
        diagnostic: String,
        #[source]
        source: Box<naga::front::wgsl::ParseError>,
    },
    #[error("{diagnostic}")]
    WgslValidation {
        diagnostic: String,
        #[source]
        source: Box<naga::WithSpan<naga::valid::ValidationError>>,
    },
    #[error("shader type layout failed: {0}")]
    TypeLayout(#[from] naga::proc::LayoutError),
    #[error("unsupported shader stage {stage:?}")]
    UnsupportedStage { stage: naga::ShaderStage },
    #[error("shader entry point count exceeds u64")]
    EntryPointCountOverflow,
    #[error("generated shader entry point ID is zero")]
    ZeroEntryPointId,
    #[error("immediate data size overflows u32")]
    ImmediateDataSizeOverflow,
    #[error("workgroup memory size overflows u32")]
    WorkgroupMemoryOverflow,
    #[error("shader contains an unnamed pipeline override")]
    UnnamedPipelineOverride,
    #[error("pipeline override IDs exhausted u32")]
    PipelineOverrideIdExhausted,
    #[error("shader contains duplicate pipeline override ID {id}")]
    DuplicatePipelineOverrideId { id: u32 },
    #[error("pipeline override is not a scalar")]
    NonScalarPipelineOverride,
    #[error("pipeline override has an unsupported scalar type")]
    UnsupportedPipelineOverrideScalar,
    #[error("compute entry '{entry}' has no workgroup size")]
    MissingComputeWorkgroupSize { entry: String },
    #[error("project compute shader '{shader}' uses @group({group}); the ComputeShader API owns group 0 only")]
    UnsupportedComputeBindingGroup { shader: String, group: u32 },
    #[error("project compute shader '{shader}' has an unnamed @binding({binding}) resource")]
    UnnamedComputeResource { shader: String, binding: u32 },
    #[error(
        "project compute shader '{shader}' uses a binding array at binding {binding}; ComputeShader does not expose binding-array mutation"
    )]
    ComputeBindingArrayUnsupported { shader: String, binding: u32 },
    #[error(
        "project compute shader '{shader}' declares more than one uniform buffer; ComputeShader uses one parameter block"
    )]
    MultipleComputeUniformBuffers { shader: String },
    #[error("{field} exceeds usize")]
    UniformSizeOverflow { field: &'static str },
    #[error("uniform block '{block}' contains an unnamed field")]
    UnnamedUniformField { block: String },
    #[error("project compute shader '{shader}' uses unsupported texture scalar kind {kind:?}")]
    UnsupportedComputeTextureScalar { shader: String, kind: naga::ScalarKind },
    #[error("project compute shader '{shader}' storage texture '{name}' at binding {binding} is not write-only")]
    ComputeStorageTextureNotWriteOnly { shader: String, name: String, binding: u32 },
    #[error("project compute shader '{shader}' storage texture '{name}' at binding {binding} has format {format:?}")]
    UnsupportedComputeStorageTextureFormat {
        shader: String,
        name: String,
        binding: u32,
        format: naga::StorageFormat,
    },
    #[error("project compute shader '{shader}' uses unsupported binding {binding} ({detail})")]
    UnsupportedComputeBinding {
        shader: String,
        binding: u32,
        detail: String,
    },
    #[error("{0}")]
    ComputeMetadata(#[from] acacia_gpu::ComputeShaderPackageError),
}

pub fn prepare_variant(variant: acacia_shader::ComposedVariant) -> Result<PreparedVariant, VariantPrepareError> {
    let (module, info) = parse_and_validate(&variant.wgsl).map_err(|error| match error {
        WgslParseValidateError::Parse { diagnostic, source } => VariantPrepareError::WgslParse { diagnostic, source },
        WgslParseValidateError::Validate { diagnostic, source } => {
            VariantPrepareError::WgslValidation { diagnostic, source }
        }
    })?;
    let interface_digest = digest_nonzero([
        b"acacia-shader-interface".as_slice(),
        variant.set_name.as_bytes(),
        variant.wgsl.as_bytes(),
    ]);
    let namespace_digest = digest_nonzero([
        b"acacia-shader-namespace".as_slice(),
        variant.set_name.as_bytes(),
        defines_bytes(&variant.defines).as_slice(),
    ]);
    let mut namespace = u64::from_le_bytes(namespace_digest[..8].try_into().unwrap());
    if namespace == 0 {
        namespace = 1;
    }

    let mut entries = Vec::with_capacity(module.entry_points.len());
    let mut entry_metadata = Vec::with_capacity(module.entry_points.len());
    let mut immediate_data_size = 0;
    let mut immediate_stages = ShaderStages::empty();
    let mut layouter = naga::proc::Layouter::default();
    layouter
        .update(module.to_ctx())
        .map_err(VariantPrepareError::TypeLayout)?;

    for (index, entry) in module.entry_points.iter().enumerate() {
        let stage = shader_stage(entry.stage)?;
        let local = u64::try_from(index)
            .ok()
            .and_then(|value| value.checked_add(1))
            .ok_or(VariantPrepareError::EntryPointCountOverflow)?;
        let id = ShaderEntryPointId::new(namespace, local).ok_or(VariantPrepareError::ZeroEntryPointId)?;
        entries.push(ShaderEntryPoint {
            stage,
            name: entry.name.clone(),
            id,
        });

        let entry_info = info.get_entry_point(index);
        let mut used_bindings = Vec::new();
        let mut sized_bindings = Vec::new();
        let mut buffer_binding_requirements = Vec::new();
        let mut uses_immediate = false;
        let mut workgroup_memory_size = 0u32;
        for (handle, variable) in module.global_variables.iter() {
            if entry_info[handle].is_empty() {
                continue;
            }
            if let Some(binding) = variable.binding {
                used_bindings.push(binding);
                if needs_array_length(variable.ty, &module.types) {
                    sized_bindings.push(binding);
                }
                if matches!(
                    variable.space,
                    naga::AddressSpace::Uniform | naga::AddressSpace::Storage { .. }
                ) {
                    let ty = match module.types[variable.ty].inner {
                        naga::TypeInner::BindingArray { base, .. } => base,
                        _ => variable.ty,
                    };
                    buffer_binding_requirements.push(EntryBufferBindingRequirement {
                        binding,
                        minimum_size: u64::from(module.types[ty].inner.size(module.to_ctx())),
                    });
                }
            }
            match variable.space {
                naga::AddressSpace::Immediate => {
                    uses_immediate = true;
                    immediate_data_size = align_to_4(layouter[variable.ty].size)?;
                    immediate_stages |= stage_bits(stage);
                }
                naga::AddressSpace::WorkGroup => {
                    workgroup_memory_size = workgroup_memory_size
                        .checked_add(layouter[variable.ty].size)
                        .ok_or(VariantPrepareError::WorkgroupMemoryOverflow)?;
                }
                _ => {}
            }
        }
        used_bindings.sort_by_key(|binding| (binding.group, binding.binding));
        buffer_binding_requirements.sort_by_key(|requirement| (requirement.binding.group, requirement.binding.binding));
        entry_metadata.push(EntryMetadata {
            used_bindings,
            sized_bindings,
            buffer_binding_requirements,
            uses_immediate,
            workgroup_size: (stage == ShaderStage::Compute).then_some(entry.workgroup_size),
            workgroup_memory_size,
        });
    }

    let overrides = overrides(&module)?;
    Ok(PreparedVariant {
        key: acacia_shader::VariantKey::new(variant.set_name, variant.defines),
        wgsl: variant.wgsl,
        module,
        info,
        interface_digest,
        entries,
        entry_metadata,
        overrides,
        immediate_data_size,
        immediate_stages,
    })
}

pub(super) fn shader_asset(variant: &PreparedVariant) -> Result<Shader, VariantPrepareError> {
    let compute = reflect_compute_metadata(variant)?;
    Ok(match compute {
        Some(metadata) => acacia_shader::engine::new_shader_with_compute(variant.key.clone(), metadata),
        None => acacia_shader::engine::new_shader(variant.key.clone()),
    })
}

fn reflect_compute_metadata(variant: &PreparedVariant) -> Result<Option<ComputeShaderMetadata>, VariantPrepareError> {
    let mut kernels = Vec::new();
    let mut used_bindings = BTreeSet::new();
    for (entry, metadata) in variant.entries.iter().zip(&variant.entry_metadata) {
        if entry.stage != ShaderStage::Compute {
            continue;
        }
        let workgroup_size =
            metadata
                .workgroup_size
                .ok_or_else(|| VariantPrepareError::MissingComputeWorkgroupSize {
                    entry: entry.name.clone(),
                })?;
        let mut bindings = Vec::with_capacity(metadata.used_bindings.len());
        for binding in &metadata.used_bindings {
            if binding.group != 0 {
                return Err(VariantPrepareError::UnsupportedComputeBindingGroup {
                    shader: variant.key.shader.clone(),
                    group: binding.group,
                });
            }
            used_bindings.insert(binding.binding);
            bindings.push(binding.binding);
        }
        bindings.sort_unstable();
        kernels.push(ComputeKernelDescriptor {
            name: entry.name.clone(),
            workgroup_size,
            bindings,
        });
    }
    if kernels.is_empty() {
        return Ok(None);
    }

    let mut layouter = naga::proc::Layouter::default();
    layouter
        .update(variant.module.to_ctx())
        .map_err(VariantPrepareError::TypeLayout)?;
    let mut bound = variant
        .module
        .global_variables
        .iter()
        .filter_map(|(_, variable)| {
            variable
                .binding
                .filter(|binding| binding.group == 0 && used_bindings.contains(&binding.binding))
                .map(|binding| (binding, variable))
        })
        .collect::<Vec<_>>();
    bound.sort_by_key(|(binding, _)| binding.binding);

    let mut uniforms = Vec::new();
    let mut storage_buffers = Vec::new();
    let mut uniform_buffers = Vec::new();
    let mut textures = Vec::new();
    let mut storage_textures = Vec::new();
    let mut uniform_size = 0usize;
    for (binding, variable) in bound {
        let name = variable
            .name
            .clone()
            .ok_or_else(|| VariantPrepareError::UnnamedComputeResource {
                shader: variant.key.shader.clone(),
                binding: binding.binding,
            })?;
        match (&variant.module.types[variable.ty].inner, variable.space) {
            (naga::TypeInner::BindingArray { .. }, _) => {
                return Err(VariantPrepareError::ComputeBindingArrayUnsupported {
                    shader: variant.key.shader.clone(),
                    binding: binding.binding,
                });
            }
            (_, naga::AddressSpace::Storage { access }) => {
                storage_buffers.push(ComputeStorageBufferLayout {
                    name,
                    binding: binding.binding,
                    read_only: !access.contains(naga::StorageAccess::STORE),
                });
            }
            (inner, naga::AddressSpace::Uniform) => {
                if !uniform_buffers.is_empty() {
                    return Err(VariantPrepareError::MultipleComputeUniformBuffers {
                        shader: variant.key.shader.clone(),
                    });
                }
                uniform_size = usize::try_from(layouter[variable.ty].size).map_err(|_| {
                    VariantPrepareError::UniformSizeOverflow {
                        field: "uniform block size",
                    }
                })?;
                reflect_uniform_fields(inner, &variant.module, &layouter, &name, &mut uniforms)?;
                uniform_buffers.push(ComputeUniformLayout {
                    name,
                    binding: binding.binding,
                });
            }
            (
                naga::TypeInner::Image {
                    dim: naga::ImageDimension::D2,
                    arrayed: false,
                    class: naga::ImageClass::Sampled { kind, multi: false },
                },
                naga::AddressSpace::Handle,
            ) => {
                let sample_type = match kind {
                    naga::ScalarKind::Float => TextureSampleClass::Float,
                    naga::ScalarKind::Sint => TextureSampleClass::Sint,
                    naga::ScalarKind::Uint => TextureSampleClass::Uint,
                    other => {
                        return Err(VariantPrepareError::UnsupportedComputeTextureScalar {
                            shader: variant.key.shader.clone(),
                            kind: *other,
                        });
                    }
                };
                textures.push(ComputeTextureLayout {
                    name,
                    binding: binding.binding,
                    sample_type,
                });
            }
            (
                naga::TypeInner::Image {
                    dim: naga::ImageDimension::D2,
                    arrayed: false,
                    class: naga::ImageClass::Storage { format, access },
                },
                naga::AddressSpace::Handle,
            ) => {
                if *access != naga::StorageAccess::STORE {
                    return Err(VariantPrepareError::ComputeStorageTextureNotWriteOnly {
                        shader: variant.key.shader.clone(),
                        name,
                        binding: binding.binding,
                    });
                }
                let Some(texture_format) = storage_texture_format(*format) else {
                    return Err(VariantPrepareError::UnsupportedComputeStorageTextureFormat {
                        shader: variant.key.shader.clone(),
                        name,
                        binding: binding.binding,
                        format: *format,
                    });
                };
                storage_textures.push(ComputeStorageTextureLayout {
                    name,
                    binding: binding.binding,
                    format: texture_format,
                });
            }
            (inner, space) => {
                return Err(VariantPrepareError::UnsupportedComputeBinding {
                    shader: variant.key.shader.clone(),
                    binding: binding.binding,
                    detail: format!("{inner:?} in {space:?}"),
                });
            }
        }
    }

    ComputeShaderMetadata::new(
        kernels,
        uniforms,
        storage_buffers,
        uniform_buffers,
        textures,
        storage_textures,
        uniform_size,
    )
    .map(Some)
    .map_err(VariantPrepareError::from)
}

/// The [`TextureFormat`] of a WGSL storage texture format. Which of them a
/// storage binding takes is `ComputeShaderMetadata`'s rule.
fn storage_texture_format(format: naga::StorageFormat) -> Option<TextureFormat> {
    match format {
        naga::StorageFormat::Rgba8Unorm => Some(TextureFormat::Rgba8Unorm),
        naga::StorageFormat::Rgba16Float => Some(TextureFormat::Rgba16Float),
        naga::StorageFormat::R32Float => Some(TextureFormat::R32Float),
        naga::StorageFormat::Rgba32Float => Some(TextureFormat::Rgba32Float),
        naga::StorageFormat::Rg11b10Ufloat => Some(TextureFormat::Rg11B10Ufloat),
        naga::StorageFormat::Rg8Unorm => Some(TextureFormat::Rg8Unorm),
        naga::StorageFormat::R8Unorm => Some(TextureFormat::R8Unorm),
        naga::StorageFormat::Rg16Float => Some(TextureFormat::Rg16Float),
        _ => None,
    }
}

fn reflect_uniform_fields(
    inner: &naga::TypeInner,
    module: &naga::Module,
    layouter: &naga::proc::Layouter,
    global_name: &str,
    output: &mut Vec<ComputeUniformField>,
) -> Result<(), VariantPrepareError> {
    match inner {
        naga::TypeInner::Struct { members, .. } => {
            for member in members {
                let name = member
                    .name
                    .clone()
                    .ok_or_else(|| VariantPrepareError::UnnamedUniformField {
                        block: global_name.to_owned(),
                    })?;
                output.push(ComputeUniformField {
                    name,
                    offset: usize::try_from(member.offset).map_err(|_| VariantPrepareError::UniformSizeOverflow {
                        field: "uniform field offset",
                    })?,
                    size: usize::try_from(layouter[member.ty].size).map_err(|_| {
                        VariantPrepareError::UniformSizeOverflow {
                            field: "uniform field size",
                        }
                    })?,
                });
            }
        }
        _ => output.push(ComputeUniformField {
            name: global_name.to_string(),
            offset: 0,
            size: usize::try_from(inner.size(module.to_ctx())).map_err(|_| {
                VariantPrepareError::UniformSizeOverflow {
                    field: "uniform field size",
                }
            })?,
        }),
    }
    Ok(())
}

fn overrides(module: &naga::Module) -> Result<Vec<ShaderOverride>, VariantPrepareError> {
    let mut result = Vec::with_capacity(module.overrides.len());
    let mut used_ids = HashSet::new();
    let mut next_id = 1u32;
    for (_, value) in module.overrides.iter() {
        let name = value.name.clone().ok_or(VariantPrepareError::UnnamedPipelineOverride)?;
        let id = match value.id {
            Some(id) => u32::from(id),
            None => {
                while used_ids.contains(&next_id) {
                    next_id = next_id
                        .checked_add(1)
                        .ok_or(VariantPrepareError::PipelineOverrideIdExhausted)?;
                }
                next_id
            }
        };
        if !used_ids.insert(id) {
            return Err(VariantPrepareError::DuplicatePipelineOverrideId { id });
        }
        result.push(ShaderOverride {
            name,
            id,
            ty: constant_type(&module.types[value.ty].inner)?,
        });
    }
    result.sort_by_key(|value| value.id);
    Ok(result)
}

fn constant_type(value: &naga::TypeInner) -> Result<PipelineConstantType, VariantPrepareError> {
    let naga::TypeInner::Scalar(scalar) = value else {
        return Err(VariantPrepareError::NonScalarPipelineOverride);
    };
    match (scalar.kind, scalar.width) {
        (naga::ScalarKind::Bool, _) => Ok(PipelineConstantType::Bool),
        (naga::ScalarKind::Sint, 4) => Ok(PipelineConstantType::I32),
        (naga::ScalarKind::Uint, 4) => Ok(PipelineConstantType::U32),
        (naga::ScalarKind::Float, 2) => Ok(PipelineConstantType::F16),
        (naga::ScalarKind::Float, 4) => Ok(PipelineConstantType::F32),
        _ => Err(VariantPrepareError::UnsupportedPipelineOverrideScalar),
    }
}

fn shader_stage(value: naga::ShaderStage) -> Result<ShaderStage, VariantPrepareError> {
    match value {
        naga::ShaderStage::Vertex => Ok(ShaderStage::Vertex),
        naga::ShaderStage::Fragment => Ok(ShaderStage::Fragment),
        naga::ShaderStage::Compute => Ok(ShaderStage::Compute),
        _ => Err(VariantPrepareError::UnsupportedStage { stage: value }),
    }
}

fn stage_bits(value: ShaderStage) -> ShaderStages {
    match value {
        ShaderStage::Vertex => ShaderStages::VERTEX,
        ShaderStage::Fragment => ShaderStages::FRAGMENT,
        ShaderStage::Compute => ShaderStages::COMPUTE,
    }
}

pub(super) fn needs_array_length(ty: naga::Handle<naga::Type>, arena: &naga::UniqueArena<naga::Type>) -> bool {
    match &arena[ty].inner {
        naga::TypeInner::Struct { members, .. } => members.last().is_some_and(|member| {
            matches!(
                arena[member.ty].inner,
                naga::TypeInner::Array {
                    size: naga::ArraySize::Dynamic,
                    ..
                }
            )
        }),
        naga::TypeInner::Array {
            size: naga::ArraySize::Dynamic,
            ..
        } => true,
        _ => false,
    }
}

fn align_to_4(value: u32) -> Result<u32, VariantPrepareError> {
    value
        .checked_add(3)
        .map(|value| value / 4 * 4)
        .ok_or(VariantPrepareError::ImmediateDataSizeOverflow)
}

fn defines_bytes(defines: &BTreeSet<String>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for define in defines {
        bytes.extend_from_slice(define.as_bytes());
        bytes.push(0);
    }
    bytes
}

pub(super) fn digest_nonzero<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
    let mut digest: [u8; 32] = hasher.finalize().into();
    if digest == [0; 32] {
        digest[0] = 1;
    }
    digest
}
