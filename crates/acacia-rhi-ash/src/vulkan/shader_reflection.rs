use acacia_rhi::{
    BufferBindingType, RhiError, RhiResult, ShaderAbiEntry, ShaderStage, StorageTextureAccess,
    TextureFormat, TextureViewDimension,
};

use crate::{AshBackendAbi, VulkanEntryPointExtension};

use super::shader_interfaces::{
    reflect_entry_interface, reject_component_decorations, ShaderEntryInterface,
};

#[derive(Debug, Clone)]
pub(super) struct NativeShaderEntry {
    pub abi: ShaderAbiEntry<VulkanEntryPointExtension>,
    pub bindings: Vec<ShaderBinding>,
    pub sampling_pairs: Vec<ShaderSamplingPair>,
    pub interface: ShaderEntryInterface,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ShaderBinding {
    pub key: ShaderBindingKey,
    pub array: ShaderBindingArray,
    pub ty: ShaderBindingType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ShaderBindingKey {
    pub descriptor_set: u32,
    pub binding: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ShaderBindingArray {
    None,
    Fixed(u32),
    Runtime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ShaderBindingType {
    Buffer {
        ty: BufferBindingType,
        minimum_size: u64,
    },
    Sampler {
        comparison: bool,
    },
    Texture {
        class: ShaderTextureClass,
        view_dimension: TextureViewDimension,
        multisampled: bool,
    },
    StorageTexture {
        access: StorageTextureAccess,
        format: TextureFormat,
        view_dimension: TextureViewDimension,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ShaderTextureClass {
    Float,
    Sint,
    Uint,
    Depth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ShaderSamplingPair {
    pub texture: ShaderBindingKey,
    pub sampler: ShaderBindingKey,
}

pub(super) fn validate_spirv_module(
    abi: &AshBackendAbi,
    payload: &[u8],
    capabilities: naga::valid::Capabilities,
) -> RhiResult<Vec<NativeShaderEntry>> {
    reject_component_decorations(payload)?;
    let options = naga::front::spv::Options {
        adjust_coordinate_space: false,
        // Naga 29 emits ShaderNonUniform but its reader does not list that declaration. The
        // caller's explicit declaration scan applies the logical-device allowlist first.
        strict_capabilities: false,
        ..Default::default()
    };
    let module = naga::front::spv::parse_u8_slice(payload, &options)
        .map_err(|error| rejected(format!("SPIR-V parsing failed: {error}")))?;
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), capabilities)
        .validate(&module)
        .map_err(|error| rejected(format!("SPIR-V validation failed: {error}")))?;
    if module.entry_points.len() != abi.shader.entry_points.len() {
        return Err(rejected(
            "SPIR-V entry point count differs from its Vulkan ABI",
        ));
    }
    let mut layouter = naga::proc::Layouter::default();
    layouter
        .update(module.to_ctx())
        .map_err(|error| rejected(format!("SPIR-V type layout failed: {error}")))?;
    let mut native_entries = Vec::with_capacity(abi.shader.entry_points.len());
    for abi_entry in &abi.shader.entry_points {
        let entry_index = module
            .entry_points
            .iter()
            .position(|entry| {
                entry.name == abi_entry.emitted_symbol
                    && shader_stage(entry.stage) == Some(abi_entry.stage)
            })
            .ok_or_else(|| {
                rejected(format!(
                    "SPIR-V entry point '{}' differs from its Vulkan ABI",
                    abi_entry.emitted_symbol
                ))
            })?;
        let entry = &module.entry_points[entry_index];
        let entry_info = info.get_entry_point(entry_index);
        let interface = reflect_entry_interface(&module, entry, entry_info.dual_source_blending)?;
        let mut bindings = Vec::new();
        let mut reflected_bindings = Vec::new();
        let mut sized_bindings = Vec::new();
        let mut buffer_requirements = Vec::new();
        let mut workgroup_memory_size = 0u32;
        let mut immediate_size = None;
        for (handle, variable) in module.global_variables.iter() {
            if entry_info[handle].is_empty() {
                continue;
            }
            if let Some(binding) = variable.binding {
                bindings.push((binding.group, binding.binding));
                reflected_bindings.push(reflect_binding(&module, variable, binding)?);
                if needs_array_length(variable.ty, &module.types) {
                    sized_bindings.push((binding.group, binding.binding));
                }
                if matches!(
                    variable.space,
                    naga::AddressSpace::Uniform | naga::AddressSpace::Storage { .. }
                ) {
                    let ty = match module.types[variable.ty].inner {
                        naga::TypeInner::BindingArray { base, .. } => base,
                        _ => variable.ty,
                    };
                    buffer_requirements.push((
                        binding.group,
                        binding.binding,
                        u64::from(module.types[ty].inner.size(module.to_ctx())),
                    ));
                }
            }
            match variable.space {
                naga::AddressSpace::WorkGroup => {
                    workgroup_memory_size = workgroup_memory_size
                        .checked_add(layouter[variable.ty].size)
                        .ok_or_else(|| rejected("SPIR-V workgroup memory size overflows u32"))?;
                }
                naga::AddressSpace::Immediate => {
                    immediate_size = Some(align_to_4(layouter[variable.ty].size)?);
                }
                _ => {}
            }
        }
        bindings.sort_unstable();
        reflected_bindings.sort_unstable_by_key(|binding| binding.key);
        sized_bindings.sort_unstable();
        buffer_requirements.sort_unstable();
        let extension = &abi_entry.extension;
        let mut expected_bindings = extension
            .bindings
            .iter()
            .map(|binding| (binding.descriptor_set, binding.descriptor_binding))
            .collect::<Vec<_>>();
        expected_bindings.sort_unstable();
        let mut expected_sized_bindings = extension
            .sized_bindings
            .iter()
            .map(|binding| physical_binding(extension, binding.group, binding.binding))
            .collect::<RhiResult<Vec<_>>>()?;
        expected_sized_bindings.sort_unstable();
        let mut expected_buffer_requirements = extension
            .buffer_binding_requirements
            .iter()
            .map(|requirement| {
                physical_binding(extension, requirement.group, requirement.binding)
                    .map(|(group, binding)| (group, binding, requirement.minimum_size))
            })
            .collect::<RhiResult<Vec<_>>>()?;
        expected_buffer_requirements.sort_unstable();
        let expected_workgroup_size =
            (abi_entry.stage == ShaderStage::Compute).then_some(entry.workgroup_size);
        if bindings != expected_bindings
            || sized_bindings != expected_sized_bindings
            || buffer_requirements != expected_buffer_requirements
            || workgroup_memory_size != extension.workgroup_memory_size
            || immediate_size != extension.push_constant_size
            || expected_workgroup_size != extension.workgroup_size
        {
            return Err(rejected(format!(
                "SPIR-V entry point '{}' metadata differs from its Vulkan ABI",
                abi_entry.emitted_symbol
            )));
        }
        let mut sampling_pairs = entry_info
            .sampling_set
            .iter()
            .filter_map(|pair| {
                let texture = module.global_variables[pair.image].binding?;
                let sampler = module.global_variables[pair.sampler].binding?;
                Some(ShaderSamplingPair {
                    texture: key(texture),
                    sampler: key(sampler),
                })
            })
            .collect::<Vec<_>>();
        sampling_pairs.sort_unstable();
        sampling_pairs.dedup();
        native_entries.push(NativeShaderEntry {
            abi: abi_entry.clone(),
            bindings: reflected_bindings,
            sampling_pairs,
            interface,
        });
    }
    Ok(native_entries)
}

fn physical_binding(
    extension: &VulkanEntryPointExtension,
    group: u32,
    binding: u32,
) -> RhiResult<(u32, u32)> {
    extension
        .bindings
        .iter()
        .find(|mapping| mapping.group == group && mapping.binding == binding)
        .map(|mapping| (mapping.descriptor_set, mapping.descriptor_binding))
        .ok_or_else(|| rejected("Vulkan ABI references an unmapped shader binding"))
}

fn reflect_binding(
    module: &naga::Module,
    variable: &naga::GlobalVariable,
    binding: naga::ResourceBinding,
) -> RhiResult<ShaderBinding> {
    let (ty, array) = match module.types[variable.ty].inner {
        naga::TypeInner::BindingArray { base, size } => (
            base,
            match size {
                naga::ArraySize::Constant(count) => ShaderBindingArray::Fixed(count.get()),
                naga::ArraySize::Dynamic => ShaderBindingArray::Runtime,
                naga::ArraySize::Pending(_) => {
                    return Err(rejected(
                        "SPIR-V resource binding array size depends on an unresolved constant",
                    ));
                }
            },
        ),
        _ => (variable.ty, ShaderBindingArray::None),
    };
    let inner = &module.types[ty].inner;
    let ty = match *inner {
        naga::TypeInner::Sampler { comparison } => ShaderBindingType::Sampler { comparison },
        naga::TypeInner::Image {
            dim,
            arrayed,
            class,
        } => reflect_image(dim, arrayed, class)?,
        _ => {
            let ty = match variable.space {
                naga::AddressSpace::Uniform => BufferBindingType::Uniform,
                naga::AddressSpace::Storage { access } => BufferBindingType::Storage {
                    read_only: access == naga::StorageAccess::LOAD,
                },
                _ => {
                    return Err(rejected(format!(
                        "SPIR-V binding {}:{} has an unsupported address space",
                        binding.group, binding.binding
                    )));
                }
            };
            ShaderBindingType::Buffer {
                ty,
                minimum_size: u64::from(inner.size(module.to_ctx())),
            }
        }
    };
    Ok(ShaderBinding {
        key: key(binding),
        array,
        ty,
    })
}

fn reflect_image(
    dimension: naga::ImageDimension,
    arrayed: bool,
    class: naga::ImageClass,
) -> RhiResult<ShaderBindingType> {
    let view_dimension = match (dimension, arrayed) {
        (naga::ImageDimension::D1, false) => TextureViewDimension::D1,
        (naga::ImageDimension::D2, false) => TextureViewDimension::D2,
        (naga::ImageDimension::D2, true) => TextureViewDimension::D2Array,
        (naga::ImageDimension::D3, false) => TextureViewDimension::D3,
        (naga::ImageDimension::Cube, false) => TextureViewDimension::Cube,
        (naga::ImageDimension::Cube, true) => TextureViewDimension::CubeArray,
        _ => return Err(rejected("SPIR-V texture view dimension is invalid")),
    };
    Ok(match class {
        naga::ImageClass::Sampled { kind, multi } => ShaderBindingType::Texture {
            class: match kind {
                naga::ScalarKind::Float => ShaderTextureClass::Float,
                naga::ScalarKind::Sint => ShaderTextureClass::Sint,
                naga::ScalarKind::Uint => ShaderTextureClass::Uint,
                _ => {
                    return Err(rejected(
                        "SPIR-V sampled texture scalar kind is unsupported",
                    ))
                }
            },
            view_dimension,
            multisampled: multi,
        },
        naga::ImageClass::Depth { multi } => ShaderBindingType::Texture {
            class: ShaderTextureClass::Depth,
            view_dimension,
            multisampled: multi,
        },
        naga::ImageClass::Storage { format, access } => ShaderBindingType::StorageTexture {
            access: storage_access(access)?,
            format: storage_format(format).ok_or_else(|| {
                rejected("SPIR-V storage texture format is unsupported by the RHI")
            })?,
            view_dimension,
        },
        naga::ImageClass::External => {
            return Err(rejected(
                "SPIR-V external textures are unsupported by the RHI",
            ));
        }
    })
}

fn storage_access(value: naga::StorageAccess) -> RhiResult<StorageTextureAccess> {
    const LOAD_STORE: naga::StorageAccess =
        naga::StorageAccess::LOAD.union(naga::StorageAccess::STORE);
    if value.contains(naga::StorageAccess::ATOMIC) {
        Ok(StorageTextureAccess::Atomic)
    } else {
        match value {
            naga::StorageAccess::LOAD => Ok(StorageTextureAccess::ReadOnly),
            naga::StorageAccess::STORE => Ok(StorageTextureAccess::WriteOnly),
            LOAD_STORE => Ok(StorageTextureAccess::ReadWrite),
            _ => Err(rejected("SPIR-V storage texture access is unsupported")),
        }
    }
}

fn storage_format(value: naga::StorageFormat) -> Option<TextureFormat> {
    use naga::StorageFormat as N;
    use TextureFormat as R;

    Some(match value {
        N::R8Unorm => R::R8Unorm,
        N::R8Snorm => R::R8Snorm,
        N::R8Uint => R::R8Uint,
        N::R8Sint => R::R8Sint,
        N::R16Uint => R::R16Uint,
        N::R16Sint => R::R16Sint,
        N::R16Float => R::R16Float,
        N::Rg8Unorm => R::Rg8Unorm,
        N::Rg8Snorm => R::Rg8Snorm,
        N::Rg8Uint => R::Rg8Uint,
        N::Rg8Sint => R::Rg8Sint,
        N::R32Uint => R::R32Uint,
        N::R32Sint => R::R32Sint,
        N::R32Float => R::R32Float,
        N::Rg16Uint => R::Rg16Uint,
        N::Rg16Sint => R::Rg16Sint,
        N::Rg16Float => R::Rg16Float,
        N::Rgba8Unorm => R::Rgba8Unorm,
        N::Rgba8Snorm => R::Rgba8Snorm,
        N::Rgba8Uint => R::Rgba8Uint,
        N::Rgba8Sint => R::Rgba8Sint,
        N::Bgra8Unorm => R::Bgra8Unorm,
        N::Rgb10a2Uint => R::Rgb10a2Uint,
        N::Rgb10a2Unorm => R::Rgb10a2Unorm,
        N::Rg11b10Ufloat => R::Rg11b10Ufloat,
        N::R64Uint => return None,
        N::Rg32Uint => R::Rg32Uint,
        N::Rg32Sint => R::Rg32Sint,
        N::Rg32Float => R::Rg32Float,
        N::Rgba16Uint => R::Rgba16Uint,
        N::Rgba16Sint => R::Rgba16Sint,
        N::Rgba16Float => R::Rgba16Float,
        N::Rgba32Uint => R::Rgba32Uint,
        N::Rgba32Sint => R::Rgba32Sint,
        N::Rgba32Float => R::Rgba32Float,
        N::R16Unorm => R::R16Unorm,
        N::R16Snorm => R::R16Snorm,
        N::Rg16Unorm => R::Rg16Unorm,
        N::Rg16Snorm => R::Rg16Snorm,
        N::Rgba16Unorm => R::Rgba16Unorm,
        N::Rgba16Snorm => R::Rgba16Snorm,
    })
}

fn needs_array_length(ty: naga::Handle<naga::Type>, arena: &naga::UniqueArena<naga::Type>) -> bool {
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

fn align_to_4(value: u32) -> RhiResult<u32> {
    value
        .checked_add(3)
        .map(|value| value / 4 * 4)
        .ok_or_else(|| rejected("SPIR-V immediate data size overflows u32"))
}

fn shader_stage(value: naga::ShaderStage) -> Option<ShaderStage> {
    Some(match value {
        naga::ShaderStage::Vertex => ShaderStage::Vertex,
        naga::ShaderStage::Fragment => ShaderStage::Fragment,
        naga::ShaderStage::Compute => ShaderStage::Compute,
        _ => return None,
    })
}

const fn key(binding: naga::ResourceBinding) -> ShaderBindingKey {
    ShaderBindingKey {
        descriptor_set: binding.group,
        binding: binding.binding,
    }
}

fn rejected(reason: impl Into<String>) -> RhiError {
    RhiError::ShaderRejected {
        reason: reason.into(),
    }
}
