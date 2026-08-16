use acacia_rhi::{
    BufferBindingType, RhiError, RhiResult, StorageTextureAccess, TextureFormat,
    TextureViewDimension,
};

use crate::{formats::texture_format, WgpuBackendAbi};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ShaderBindingKey {
    pub(crate) group: u32,
    pub(crate) binding: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ShaderBinding {
    pub(crate) key: ShaderBindingKey,
    pub(crate) array: ShaderBindingArray,
    pub(crate) ty: ShaderBindingType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShaderBindingArray {
    None,
    Fixed(u32),
    Runtime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShaderBindingType {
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
pub(crate) enum ShaderTextureClass {
    Float,
    Sint,
    Uint,
    Depth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ShaderSamplingPair {
    pub(crate) texture: ShaderBindingKey,
    pub(crate) sampler: ShaderBindingKey,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShaderEntryInterface {
    pub(crate) bindings: Vec<ShaderBinding>,
    pub(crate) sampling_pairs: Vec<ShaderSamplingPair>,
    pub(crate) workgroup_size: [u32; 3],
    pub(crate) workgroup_memory_size: u32,
}

pub(crate) fn reflect_entry_interfaces(
    abi: &WgpuBackendAbi,
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
) -> RhiResult<Vec<ShaderEntryInterface>> {
    let mut layouter = naga::proc::Layouter::default();
    layouter
        .update(module.to_ctx())
        .map_err(|error| rejected(format!("shader type layout failed: {error}")))?;
    abi.shader
        .entry_points
        .iter()
        .map(|abi_entry| {
            let entry_index = module
                .entry_points
                .iter()
                .position(|entry| entry.name == abi_entry.emitted_symbol)
                .ok_or_else(|| {
                    rejected(format!(
                        "WGSL entry point '{}' disappeared during reflection",
                        abi_entry.emitted_symbol
                    ))
                })?;
            let entry = &module.entry_points[entry_index];
            let entry_info = info.get_entry_point(entry_index);
            let mut bindings = Vec::new();
            let mut workgroup_memory_size = 0u32;
            for (handle, variable) in module.global_variables.iter() {
                if entry_info[handle].is_empty() {
                    continue;
                }
                if variable.space == naga::AddressSpace::WorkGroup {
                    workgroup_memory_size = add_workgroup_memory_size(
                        workgroup_memory_size,
                        layouter[variable.ty].size,
                    )?;
                }
                let Some(binding) = variable.binding else {
                    continue;
                };
                bindings.push(reflect_binding(module, variable, binding)?);
            }
            bindings.sort_unstable_by_key(|binding| binding.key);

            let mut sampling_pairs: Vec<_> = entry_info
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
                .collect();
            sampling_pairs.sort_unstable();
            sampling_pairs.dedup();
            Ok(ShaderEntryInterface {
                bindings,
                sampling_pairs,
                workgroup_size: entry.workgroup_size,
                workgroup_memory_size,
            })
        })
        .collect()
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
                        "WGSL resource binding array sizes cannot depend on pipeline overrides",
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
                        "WGSL binding {}:{} has an unsupported address space",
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
    let view_dimension = view_dimension(dimension, arrayed)?;
    Ok(match class {
        naga::ImageClass::Sampled { kind, multi } => ShaderBindingType::Texture {
            class: match kind {
                naga::ScalarKind::Float => ShaderTextureClass::Float,
                naga::ScalarKind::Sint => ShaderTextureClass::Sint,
                naga::ScalarKind::Uint => ShaderTextureClass::Uint,
                _ => return Err(rejected("WGSL sampled texture scalar kind is unsupported")),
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
            format: storage_format(format)
                .ok_or_else(|| rejected("WGSL storage texture format is unsupported by the RHI"))?,
            view_dimension,
        },
        naga::ImageClass::External => {
            return Err(rejected(
                "WGSL external textures are unsupported by the RHI",
            ));
        }
    })
}

fn view_dimension(
    dimension: naga::ImageDimension,
    arrayed: bool,
) -> RhiResult<TextureViewDimension> {
    match (dimension, arrayed) {
        (naga::ImageDimension::D1, false) => Ok(TextureViewDimension::D1),
        (naga::ImageDimension::D2, false) => Ok(TextureViewDimension::D2),
        (naga::ImageDimension::D2, true) => Ok(TextureViewDimension::D2Array),
        (naga::ImageDimension::D3, false) => Ok(TextureViewDimension::D3),
        (naga::ImageDimension::Cube, false) => Ok(TextureViewDimension::Cube),
        (naga::ImageDimension::Cube, true) => Ok(TextureViewDimension::CubeArray),
        _ => Err(rejected("WGSL texture view dimension is invalid")),
    }
}

fn storage_access(access: naga::StorageAccess) -> RhiResult<StorageTextureAccess> {
    const LOAD_STORE: naga::StorageAccess =
        naga::StorageAccess::LOAD.union(naga::StorageAccess::STORE);
    if access.contains(naga::StorageAccess::ATOMIC) {
        Ok(StorageTextureAccess::Atomic)
    } else {
        match access {
            naga::StorageAccess::LOAD => Ok(StorageTextureAccess::ReadOnly),
            naga::StorageAccess::STORE => Ok(StorageTextureAccess::WriteOnly),
            LOAD_STORE => Ok(StorageTextureAccess::ReadWrite),
            _ => Err(rejected("WGSL storage texture access is unsupported")),
        }
    }
}

fn storage_format(value: naga::StorageFormat) -> Option<TextureFormat> {
    crate::formats::all_texture_formats()
        .into_iter()
        .find(|format| naga_storage_format(texture_format(*format)) == Some(value))
}

fn naga_storage_format(value: wgpu::TextureFormat) -> Option<naga::StorageFormat> {
    use naga::StorageFormat as N;
    use wgpu::TextureFormat as W;
    Some(match value {
        W::R8Unorm => N::R8Unorm,
        W::R8Snorm => N::R8Snorm,
        W::R8Uint => N::R8Uint,
        W::R8Sint => N::R8Sint,
        W::R16Uint => N::R16Uint,
        W::R16Sint => N::R16Sint,
        W::R16Float => N::R16Float,
        W::Rg8Unorm => N::Rg8Unorm,
        W::Rg8Snorm => N::Rg8Snorm,
        W::Rg8Uint => N::Rg8Uint,
        W::Rg8Sint => N::Rg8Sint,
        W::R32Uint => N::R32Uint,
        W::R32Sint => N::R32Sint,
        W::R32Float => N::R32Float,
        W::Rg16Uint => N::Rg16Uint,
        W::Rg16Sint => N::Rg16Sint,
        W::Rg16Float => N::Rg16Float,
        W::Rgba8Unorm => N::Rgba8Unorm,
        W::Rgba8Snorm => N::Rgba8Snorm,
        W::Rgba8Uint => N::Rgba8Uint,
        W::Rgba8Sint => N::Rgba8Sint,
        W::Bgra8Unorm => N::Bgra8Unorm,
        W::Rgb10a2Uint => N::Rgb10a2Uint,
        W::Rgb10a2Unorm => N::Rgb10a2Unorm,
        W::Rg11b10Ufloat => N::Rg11b10Ufloat,
        W::Rg32Uint => N::Rg32Uint,
        W::Rg32Sint => N::Rg32Sint,
        W::Rg32Float => N::Rg32Float,
        W::Rgba16Uint => N::Rgba16Uint,
        W::Rgba16Sint => N::Rgba16Sint,
        W::Rgba16Float => N::Rgba16Float,
        W::Rgba32Uint => N::Rgba32Uint,
        W::Rgba32Sint => N::Rgba32Sint,
        W::Rgba32Float => N::Rgba32Float,
        W::R16Unorm => N::R16Unorm,
        W::R16Snorm => N::R16Snorm,
        W::Rg16Unorm => N::Rg16Unorm,
        W::Rg16Snorm => N::Rg16Snorm,
        W::Rgba16Unorm => N::Rgba16Unorm,
        W::Rgba16Snorm => N::Rgba16Snorm,
        _ => return None,
    })
}

const fn key(binding: naga::ResourceBinding) -> ShaderBindingKey {
    ShaderBindingKey {
        group: binding.group,
        binding: binding.binding,
    }
}

fn add_workgroup_memory_size(total: u32, additional: u32) -> RhiResult<u32> {
    total
        .checked_add(additional)
        .ok_or_else(|| rejected("workgroup memory size overflows u32"))
}

fn rejected(reason: impl Into<String>) -> RhiError {
    RhiError::ShaderRejected {
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use acacia_rhi::{
        ShaderAbiCore, ShaderAbiEntry, ShaderEntryPointId, ShaderStage, ShaderStages,
    };

    use super::*;
    use crate::WgpuBackendAbi;

    #[test]
    fn reflection_derives_checked_per_entry_workgroup_storage_size() {
        // Old wgpu: reflected no storage size and skipped the limit; old Metal: carried a checked per-entry ABI size.
        let module = naga::front::wgsl::parse_str(
            "var<workgroup> first: array<u32, 4>;\n\
             var<workgroup> second: vec4<u32>;\n\
             @compute @workgroup_size(1)\n\
             fn uses_first() { first[0] = 1u; }\n\
             @compute @workgroup_size(1)\n\
             fn uses_both() { first[0] = second.x; }",
        )
        .expect("test WGSL parses");
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("test WGSL validates");
        let abi = WgpuBackendAbi {
            shader: ShaderAbiCore {
                interface_digest: [1; 32],
                entry_points: vec![
                    ShaderAbiEntry {
                        id: ShaderEntryPointId::new(1, 1).expect("nonzero entry point"),
                        stage: ShaderStage::Compute,
                        emitted_symbol: "uses_first".to_string(),
                        extension: (),
                    },
                    ShaderAbiEntry {
                        id: ShaderEntryPointId::new(1, 2).expect("nonzero entry point"),
                        stage: ShaderStage::Compute,
                        emitted_symbol: "uses_both".to_string(),
                        extension: (),
                    },
                ],
            },
            overrides: Vec::new(),
            immediate_data_size: 0,
            immediate_stages: ShaderStages::empty(),
        };
        let interfaces = reflect_entry_interfaces(&abi, &module, &info).unwrap();
        assert_eq!(interfaces[0].workgroup_memory_size, 16);
        assert_eq!(interfaces[1].workgroup_memory_size, 32);
        assert!(matches!(
            add_workgroup_memory_size(u32::MAX, 1),
            Err(RhiError::ShaderRejected { reason })
                if reason == "workgroup memory size overflows u32"
        ));
    }
}
