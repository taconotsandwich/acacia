//! naga-derived bind-layout reflection for emitted variants.
//!
//! A hand-written backend consuming the AOT artifact tree must create its
//! pipeline layouts (Metal argument tables / Vulkan descriptor set layouts)
//! without runtime reflection. This module bakes the data it needs at
//! emission time, straight from the same override-resolved naga module the
//! codegen backends consume: per bind group, every declared binding with its
//! stage visibility and concrete binding type, plus the module's entry
//! points and compute workgroup sizes.
//!
//! The reflection is target-agnostic: groups, bindings, visibility, and
//! workgroup sizes are naga-module facts identical for MSL and SPIR-V, so
//! one reflection record serves both artifacts of a variant. Target-specific
//! remappings (the deterministic MSL per-class slot scheme) are documented
//! in `backends.rs` and re-derivable from the same record.
//!
//! Vocabulary follows WebGPU's bind-group-layout terms, serialized as
//! snake_case JSON so the consumer needs no Rust types.

use std::collections::BTreeMap;

use acacia_rhi::{ShaderStage, TextureViewDimension};
use naga::common::wgsl::ToWgsl;
use serde::{Deserialize, Serialize};

use super::backends::entry_point_stage;

mod view_dimension_serde {
    use acacia_rhi::TextureViewDimension;
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(dim: &TextureViewDimension, s: S) -> Result<S::Ok, S::Error> {
        let token = match dim {
            TextureViewDimension::D1 => "1d",
            TextureViewDimension::D2 => "2d",
            TextureViewDimension::D2Array => "2d_array",
            TextureViewDimension::Cube => "cube",
            TextureViewDimension::CubeArray => "cube_array",
            TextureViewDimension::D3 => "3d",
        };
        s.serialize_str(token)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<TextureViewDimension, D::Error> {
        let token = String::deserialize(d)?;
        match token.as_str() {
            "1d" => Ok(TextureViewDimension::D1),
            "2d" => Ok(TextureViewDimension::D2),
            "2d_array" => Ok(TextureViewDimension::D2Array),
            "cube" => Ok(TextureViewDimension::Cube),
            "cube_array" => Ok(TextureViewDimension::CubeArray),
            "3d" => Ok(TextureViewDimension::D3),
            other => Err(serde::de::Error::custom(format!(
                "unknown texture view dimension '{other}'"
            ))),
        }
    }
}

/// Texture sample type of a sampled-texture binding. `Float` filterability
/// is a device/format fact the backend decides; naga modules cannot express
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureSampleType {
    Float,
    Depth,
    Sint,
    Uint,
}

/// Access mode of a storage-texture binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageTextureAccess {
    ReadOnly,
    WriteOnly,
    ReadWrite,
}

/// Declared element count of a `binding_array` binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindingArraySize {
    /// `binding_array<T, N>`: the layout must declare exactly N elements.
    Fixed(u32),
    /// `binding_array<T>`: the element count is a layout-time choice (the
    /// engine's bindless material array sizes it to
    /// `BINDLESS_TEXTURE_ARRAY_SIZE`, partially bound).
    Dynamic,
}

/// Concrete binding type of one bind-group entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BindingType {
    UniformBuffer {
        /// Minimum buffer size the shader can be bound to, from the naga
        /// type layout. For types ending in a runtime-sized array this is
        /// the size with one element (naga's convention, matching wgpu's
        /// implicit-layout derivation). `None` when naga cannot size the
        /// type.
        min_binding_size: Option<u64>,
    },
    StorageBuffer {
        read_only: bool,
        /// See `UniformBuffer::min_binding_size`.
        min_binding_size: Option<u64>,
    },
    SampledTexture {
        sample_type: TextureSampleType,
        #[serde(with = "view_dimension_serde")]
        view_dimension: TextureViewDimension,
        multisampled: bool,
    },
    Sampler {
        /// `true` for `sampler_comparison`. Plain `sampler` bindings report
        /// `false`; filtering vs non-filtering is a layout-time choice the
        /// module cannot express.
        comparison: bool,
    },
    StorageTexture {
        /// WGSL texel format token (e.g. `r32float`, `rgba16float`).
        format: String,
        access: StorageTextureAccess,
        #[serde(with = "view_dimension_serde")]
        view_dimension: TextureViewDimension,
    },
}

/// One declared binding of a bind group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReflectedBinding {
    pub binding: u32,
    /// Entry-point stages that actually use the binding, in fixed
    /// vertex/fragment/compute order. Empty when the module declares the
    /// binding but no entry point references it; such entries may be
    /// omitted from (or zero-visibility in) the created layout.
    pub visibility: Vec<ShaderStage>,
    /// `Some` when the binding is a `binding_array`; `None` for scalar
    /// bindings.
    pub count: Option<BindingArraySize>,
    #[serde(rename = "type")]
    pub ty: BindingType,
}

/// One bind group: its index and declared bindings, sorted by binding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReflectedGroup {
    pub group: u32,
    pub entries: Vec<ReflectedBinding>,
}

/// One entry point of the variant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReflectedEntryPoint {
    pub name: String,
    pub stage: ShaderStage,
    /// `Some` for compute entry points; `None` for vertex/fragment.
    pub workgroup_size: Option<[u32; 3]>,
}

/// Baked bind-layout reflection for one composed variant. Serialized as one
/// pretty-printed JSON file per variant in the artifact tree (`reflect/`),
/// content-key-addressed exactly like the code artifacts it describes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariantReflection {
    pub crate_name: String,
    pub set_name: String,
    pub defines: std::collections::BTreeSet<String>,
    /// Same content key scheme as the runtime variant cache and the emitted
    /// artifact filenames (see [`acacia_shader::content_key`]).
    pub content_key: u64,
    /// Bind groups sorted by group index.
    pub groups: Vec<ReflectedGroup>,
    /// Entry points in module order.
    pub entry_points: Vec<ReflectedEntryPoint>,
}

impl VariantReflection {
    /// Content-key-addressed filename inside the `reflect/` subdirectory.
    pub fn file_name(&self) -> String {
        format!("{}.{:016x}.reflect.json", self.set_name, self.content_key)
    }
}

/// Extract bind groups and entry points from an override-resolved, validated
/// module.
pub(super) fn reflect_module(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
) -> Result<(Vec<ReflectedGroup>, Vec<ReflectedEntryPoint>), String> {
    let mut groups: BTreeMap<u32, Vec<ReflectedBinding>> = BTreeMap::new();

    for (handle, var) in module.global_variables.iter() {
        let Some(res) = &var.binding else { continue };

        let mut visibility = Vec::new();
        for stage in [ShaderStage::Vertex, ShaderStage::Fragment, ShaderStage::Compute] {
            let used = module.entry_points.iter().enumerate().any(|(index, ep)| {
                entry_point_stage(ep.stage) == Ok(stage) && !info.get_entry_point(index)[handle].is_empty()
            });
            if used {
                visibility.push(stage);
            }
        }

        let (count, ty_inner) = match &module.types[var.ty].inner {
            naga::TypeInner::BindingArray { base, size } => {
                let count = match *size {
                    naga::ArraySize::Constant(n) => BindingArraySize::Fixed(n.get()),
                    naga::ArraySize::Dynamic => BindingArraySize::Dynamic,
                    naga::ArraySize::Pending(_) => {
                        return Err(binding_error(res, "binding_array size is an unresolved override"));
                    }
                };
                (Some(count), &module.types[*base].inner)
            }
            inner => (None, inner),
        };

        let ty = classify_binding(module, var, ty_inner).map_err(|message| binding_error(res, &message))?;

        groups.entry(res.group).or_default().push(ReflectedBinding {
            binding: res.binding,
            visibility,
            count,
            ty,
        });
    }

    let groups = groups
        .into_iter()
        .map(|(group, mut entries)| {
            entries.sort_by_key(|entry| entry.binding);
            ReflectedGroup { group, entries }
        })
        .collect();

    let mut entry_points = Vec::with_capacity(module.entry_points.len());
    for ep in &module.entry_points {
        let stage = entry_point_stage(ep.stage)?;
        entry_points.push(ReflectedEntryPoint {
            name: ep.name.clone(),
            stage,
            workgroup_size: match stage {
                ShaderStage::Compute => Some(ep.workgroup_size),
                ShaderStage::Vertex | ShaderStage::Fragment => None,
            },
        });
    }

    Ok((groups, entry_points))
}

fn binding_error(res: &naga::ResourceBinding, message: &str) -> String {
    format!(
        "reflection of @group({}) @binding({}): {message}",
        res.group, res.binding
    )
}

/// Classify one binding's (non-array) type into its WebGPU layout entry.
fn classify_binding(
    module: &naga::Module,
    var: &naga::GlobalVariable,
    inner: &naga::TypeInner,
) -> Result<BindingType, String> {
    match *inner {
        naga::TypeInner::Image { dim, arrayed, class } => {
            let view_dimension = view_dimension(dim, arrayed)?;
            match class {
                naga::ImageClass::Sampled { kind, multi } => Ok(BindingType::SampledTexture {
                    sample_type: sample_type(kind)?,
                    view_dimension,
                    multisampled: multi,
                }),
                naga::ImageClass::Depth { multi } => Ok(BindingType::SampledTexture {
                    sample_type: TextureSampleType::Depth,
                    view_dimension,
                    multisampled: multi,
                }),
                naga::ImageClass::Storage { format, access } => Ok(BindingType::StorageTexture {
                    format: format.to_wgsl().to_string(),
                    access: storage_access(access)?,
                    view_dimension,
                }),
                naga::ImageClass::External => {
                    Err("unsupported external texture: the engine corpus never authors texture_external".to_string())
                }
            }
        }
        naga::TypeInner::Sampler { comparison } => Ok(BindingType::Sampler { comparison }),
        ref data => match var.space {
            naga::AddressSpace::Uniform => Ok(BindingType::UniformBuffer {
                min_binding_size: data.try_size(module.to_ctx()).map(u64::from),
            }),
            naga::AddressSpace::Storage { access } => Ok(BindingType::StorageBuffer {
                read_only: !access.contains(naga::StorageAccess::STORE),
                min_binding_size: data.try_size(module.to_ctx()).map(u64::from),
            }),
            ref space => Err(format!("unsupported binding: type {data:?} in address space {space:?}")),
        },
    }
}

fn sample_type(kind: naga::ScalarKind) -> Result<TextureSampleType, String> {
    match kind {
        naga::ScalarKind::Float => Ok(TextureSampleType::Float),
        naga::ScalarKind::Sint => Ok(TextureSampleType::Sint),
        naga::ScalarKind::Uint => Ok(TextureSampleType::Uint),
        kind => Err(format!("unsupported texture sample kind {kind:?}")),
    }
}

fn view_dimension(dim: naga::ImageDimension, arrayed: bool) -> Result<TextureViewDimension, String> {
    match (dim, arrayed) {
        (naga::ImageDimension::D1, false) => Ok(TextureViewDimension::D1),
        (naga::ImageDimension::D2, false) => Ok(TextureViewDimension::D2),
        (naga::ImageDimension::D2, true) => Ok(TextureViewDimension::D2Array),
        (naga::ImageDimension::Cube, false) => Ok(TextureViewDimension::Cube),
        (naga::ImageDimension::Cube, true) => Ok(TextureViewDimension::CubeArray),
        (naga::ImageDimension::D3, false) => Ok(TextureViewDimension::D3),
        (dim, true) => Err(format!("unsupported arrayed {dim:?} texture")),
    }
}

fn storage_access(access: naga::StorageAccess) -> Result<StorageTextureAccess, String> {
    let load = access.contains(naga::StorageAccess::LOAD);
    let store = access.contains(naga::StorageAccess::STORE);
    match (load, store) {
        (true, true) => Ok(StorageTextureAccess::ReadWrite),
        (false, true) => Ok(StorageTextureAccess::WriteOnly),
        (true, false) => Ok(StorageTextureAccess::ReadOnly),
        (false, false) => Err(format!("storage texture with no access: {access:?}")),
    }
}
