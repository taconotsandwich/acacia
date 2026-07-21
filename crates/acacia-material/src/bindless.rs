//! Bindless texture array registry for GPU-driven multi-material batching
//! (spec task #15).
//!
//! Owns a single `binding_array<texture_2d<f32>>` plus one shared sampler on a
//! dedicated bind group (group 5). The GPU-driven unlit pipeline's `BINDLESS`
//! variant indexes this array per instance (by `InstanceData::material_id`), so
//! a single draw of N instances can sample N distinct albedo textures with no
//! per-draw texture rebind -- completing the multi-material batching that the
//! homogeneous (#4) and multi-mesh (#5) GPU-driven paths left to one shared
//! material.
//!
//! The array is declared with a fixed capacity and relies on
//! `PARTIALLY_BOUND_BINDING_ARRAY` so unused trailing slots may be left unbound;
//! the layout marks the array binding with `count: Some(..)` and visibility
//! `FRAGMENT`. The registry is purely additive: it exists only when explicitly
//! constructed and inserted, and the non-bindless pipelines never reference it.
//!
//! Alongside the texture array the group also carries a per-material parameter
//! storage buffer (binding 2): one [`MaterialParams`] per bindless slot,
//! indexed by the same per-instance `material_index`. This lets a single
//! GPU-driven draw mix instances with DIFFERENT base colours / tiling / offset
//! / alpha cutoff -- the bindless fragment reads its own slot's params rather
//! than every instance sharing the one group-3 uniform. With it the eligibility
//! gate no longer needs the group-3 uniform to be the neutral identity.

use std::collections::HashMap;
use std::num::NonZeroU32;

use acacia_ecs::Resource;
use acacia_gpu::{GpuDevice, TextureStore, BINDLESS_TEXTURE_ARRAY_SIZE};

/// Bind group index reserved for the bindless texture array. Groups 0-4 are
/// taken by the existing unlit pipelines (camera / empty / model-or-empty /
/// material / instances). Group 5 is free and the device requests
/// `max_bind_groups >= 7`, so this never collides.
pub const BINDLESS_GROUP: u32 = 5;

/// Default capacity of the bindless albedo array. Mirrors the GPU crate's
/// `BINDLESS_TEXTURE_ARRAY_SIZE` (the same value the device raises
/// `max_sampled_textures_per_shader_stage` to fit), so the declared array size
/// and the requested limit can never drift. With `PARTIALLY_BOUND_BINDING_ARRAY`,
/// registering fewer than this is fine: unused slots stay unbound.
pub const DEFAULT_BINDLESS_CAPACITY: u32 = BINDLESS_TEXTURE_ARRAY_SIZE;

/// Per-material parameters for the bindless GPU-driven unlit AND lit paths, one
/// entry per bindless slot (indexed by the per-instance `material_index`).
/// Mirrors the `MaterialParams` struct in `unlit.wgsl` / `lit/forward.wgsl` (and
/// the field order of [`crate::unlit::UnlitMaterialUniforms`] /
/// [`crate::lit::LitMaterialUniforms`]): `base_color` vec4, `tiling` vec2,
/// `offset` vec2, `alpha_cutoff` f32, `has_texture` u32, `shininess` f32, then 4
/// bytes of padding to a 16-byte stride so the std430 storage array layout
/// matches.
///
/// Carrying these per-slot is what widens GPU-driven eligibility past the
/// neutral-uniform constraint: the bindless fragment reads each instance's own
/// record here instead of every instance sharing the one group-3 uniform. The
/// unlit fragment ignores `shininess`; the lit (Blinn-Phong) fragment uses it as
/// the specular exponent, exactly as the legacy group-3 `LitMaterialUniforms`
/// would, so a single GPU-driven lit draw can mix instances with different
/// shininess.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MaterialParams {
    pub base_color: [f32; 4],
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
    pub alpha_cutoff: f32,
    pub has_texture: u32,
    /// Blinn-Phong specular exponent. Read only by the lit bindless fragment;
    /// the unlit fragment never references it (so any value is harmless there).
    pub shininess: f32,
    pub _pad: f32,
}

impl Default for MaterialParams {
    /// The neutral identity: white base colour, identity tiling/offset, no
    /// cutoff, no texture, and the engine's default shininess (32.0, matching
    /// [`crate::lit::LitMaterial::default`]). Used to fill unregistered slots so
    /// an out-of-range or gap index reads a well-defined record rather than
    /// garbage.
    fn default() -> Self {
        Self {
            base_color: [1.0, 1.0, 1.0, 1.0],
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_cutoff: 0.0,
            has_texture: 0,
            shininess: 32.0,
            _pad: 0.0,
        }
    }
}

/// Owns the bindless texture array, its sampler, the per-material params storage
/// buffer, the group layout, and the bind group.
///
/// Presence of this resource (together with `GpuDrivenDraw::bindless`) opts the
/// unlit forward pass into the bindless GPU-driven draw. Absent it, every draw
/// path is byte-identical to before.
pub struct BindlessTextures {
    capacity: u32,
    sampler: acacia_gpu::api::Sampler,
    layout: acacia_gpu::api::BindGroupLayout,
    /// Texture views registered so far, indexed by their bindless slot. Owned
    /// here so they outlive the bind group built from them.
    views: HashMap<u32, acacia_gpu::api::TextureView>,
    /// Per-slot material params registered so far, indexed by bindless slot.
    /// Uploaded into `params_buffer` (densely, gaps filled with the neutral
    /// default) by `rebuild_bind_group`.
    params: HashMap<u32, MaterialParams>,
    /// Storage buffer holding the dense `array<MaterialParams>` the bindless
    /// fragment indexes by `material_index`. Rebuilt by `rebuild_bind_group`.
    params_buffer: Option<acacia_gpu::api::Buffer>,
    /// Rebuilt by `rebuild_bind_group` whenever the registered set changes.
    bind_group: Option<acacia_gpu::api::BindGroup>,
}

impl Resource for BindlessTextures {}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for BindlessTextures {}

#[cfg(target_arch = "wasm32")]
unsafe impl Sync for BindlessTextures {}

impl BindlessTextures {
    /// Create a registry with the default capacity.
    pub fn new(gpu: &GpuDevice) -> Result<Self, acacia_gpu::GpuError> {
        Self::with_capacity(gpu, DEFAULT_BINDLESS_CAPACITY)
    }

    /// Create a registry whose array can hold up to `capacity` textures.
    pub fn with_capacity(gpu: &GpuDevice, capacity: u32) -> Result<Self, acacia_gpu::GpuError> {
        let capacity = capacity.max(1);
        // Match the per-material default sampler (`TextureSampler::default()` in
        // acacia-material) EXACTLY -- Repeat wrap on U/V + Linear mag/min/mipmap
        // -- so a GPU-driven instance samples its albedo byte-identically to the
        // legacy group-3 path, whose bind group now binds per-slot samplers that
        // default to Repeat. The bindless array shares ONE sampler across every
        // texture, so authored non-default per-material samplers are not honored
        // on the GPU-driven path; default-sampler content (the common case)
        // stays byte-identical between the two paths.
        let sampler = gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
            label: Some("bindless_sampler"),
            address_mode_u: acacia_gpu::api::AddressMode::Repeat,
            address_mode_v: acacia_gpu::api::AddressMode::Repeat,
            mag_filter: acacia_gpu::api::FilterMode::Linear,
            min_filter: acacia_gpu::api::FilterMode::Linear,
            mipmap_filter: acacia_gpu::api::MipmapFilterMode::Linear,
            ..Default::default()
        })?;

        let layout = gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
            label: Some("bindless_textures"),
            entries: &[
                acacia_gpu::api::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                    ty: acacia_gpu::api::BindingType::Texture {
                        sample_type: acacia_gpu::api::TextureSampleType::Float { filterable: true },
                        view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: Some(NonZeroU32::new(capacity).expect("capacity >= 1")),
                },
                acacia_gpu::api::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                    ty: acacia_gpu::api::BindingType::Sampler(
                        acacia_gpu::api::SamplerBindingType::Filtering,
                    ),
                    count: None,
                },
                // Per-material params storage buffer: one `MaterialParams`
                // per slot, read-only in the fragment stage. Indexed by the
                // per-instance `material_index`, exactly like the texture
                // array above.
                acacia_gpu::api::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                    ty: acacia_gpu::api::BindingType::Buffer {
                        ty: acacia_gpu::api::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        })?;

        Ok(Self {
            capacity,
            sampler,
            layout,
            views: HashMap::new(),
            params: HashMap::new(),
            params_buffer: None,
            bind_group: None,
        })
    }

    /// The bindless array capacity (number of declared slots).
    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    /// The bind group layout for group 5; passed to the bindless pipeline.
    pub fn layout(&self) -> &acacia_gpu::api::BindGroupLayout {
        &self.layout
    }

    /// The current bind group, or `None` until `rebuild_bind_group` runs after
    /// at least one texture is registered.
    pub fn bind_group(&self) -> Option<&acacia_gpu::api::BindGroup> {
        self.bind_group.as_ref()
    }

    /// Register the default view of `texture` (looked up in `textures`) at the
    /// bindless `slot`. Overwrites any view previously at that slot. The bind
    /// group is invalidated; call `rebuild_bind_group` before drawing.
    ///
    /// Returns `false` if `slot` is out of range or the texture handle is
    /// unknown.
    pub fn register(
        &mut self,
        slot: u32,
        texture: acacia_gpu::TextureHandle,
        textures: &TextureStore,
    ) -> bool {
        if slot >= self.capacity {
            return false;
        }
        let Ok(view) = textures.view(texture) else {
            return false;
        };
        // `TextureView` is refcounted internally; cloning keeps the GPU resource
        // alive independently of the store for the registry's lifetime.
        self.views.insert(slot, view.clone());
        self.bind_group = None;
        true
    }

    /// Register this slot's per-material params (base colour / tiling / offset /
    /// alpha cutoff / has_texture), uploaded into the params storage buffer on
    /// the next `rebuild_bind_group`. Overwrites any params previously at the
    /// slot. The bind group is invalidated. Returns `false` when `slot` is out
    /// of range.
    pub fn register_params(&mut self, slot: u32, params: MaterialParams) -> bool {
        if slot >= self.capacity {
            return false;
        }
        self.params.insert(slot, params);
        self.bind_group = None;
        true
    }

    /// Register a raw `acacia_gpu::api::TextureView` directly at `slot` (used by tests and
    /// callers that build views outside the `TextureStore`). Returns `false`
    /// when `slot` is out of range.
    pub fn register_view(&mut self, slot: u32, view: acacia_gpu::api::TextureView) -> bool {
        if slot >= self.capacity {
            return false;
        }
        self.views.insert(slot, view);
        self.bind_group = None;
        true
    }

    /// (Re)build the group-5 bind group from the registered views + params and a
    /// single fallback view used for every unregistered texture slot.
    ///
    /// `PARTIALLY_BOUND_BINDING_ARRAY` permits trailing slots to be unbound, but
    /// shaders that index an unregistered *interior* slot are UB; binding a
    /// known fallback for every gap keeps every index well-defined. `fallback`
    /// is typically a 1x1 white texture's view. The params storage buffer is
    /// built to the SAME length as the texture view list (gaps filled with the
    /// neutral [`MaterialParams::default`]) so every valid `material_index`
    /// resolves a params record too.
    pub fn rebuild_bind_group(
        &mut self,
        gpu: &GpuDevice,
        fallback: &acacia_gpu::api::TextureView,
    ) -> Result<(), acacia_gpu::GpuError> {
        // Build a dense [0, max_registered] view list so each slot resolves to
        // either its registered view or the fallback. Capping at the highest
        // registered slot keeps the bound count small while satisfying every
        // index the shader can produce for a registered material. The params
        // buffer spans the same range (the storage array is indexed by the same
        // `material_index`), so size it to the max of the two registered sets.
        let highest = self.views.keys().chain(self.params.keys()).copied().max();
        let Some(highest) = highest else {
            // Nothing registered yet: bind a single fallback + one neutral
            // params entry so the array and storage buffer are non-empty and
            // the group is valid.
            let views = [fallback];
            let params = [MaterialParams::default()];
            self.params_buffer = Some(Self::make_params_buffer(gpu, &params)?);
            self.bind_group = Some(self.make_bind_group(gpu, &views)?);
            return Ok(());
        };
        let len = (highest + 1) as usize;
        let mut views: Vec<&acacia_gpu::api::TextureView> = Vec::with_capacity(len);
        let mut params: Vec<MaterialParams> = Vec::with_capacity(len);
        for slot in 0..len as u32 {
            match self.views.get(&slot) {
                Some(view) => views.push(view),
                None => views.push(fallback),
            }
            params.push(self.params.get(&slot).copied().unwrap_or_default());
        }
        self.params_buffer = Some(Self::make_params_buffer(gpu, &params)?);
        self.bind_group = Some(self.make_bind_group(gpu, &views)?);
        Ok(())
    }

    /// Create the per-material params storage buffer from a dense slice.
    fn make_params_buffer(
        gpu: &GpuDevice,
        params: &[MaterialParams],
    ) -> Result<acacia_gpu::api::Buffer, acacia_gpu::GpuError> {
        gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("bindless_material_params"),
            contents: bytemuck::cast_slice(params),
            usage: acacia_gpu::api::BufferUsages::STORAGE,
        })
    }

    fn make_bind_group(
        &self,
        gpu: &GpuDevice,
        views: &[&acacia_gpu::api::TextureView],
    ) -> Result<acacia_gpu::api::BindGroup, acacia_gpu::GpuError> {
        let params_buffer = self
            .params_buffer
            .as_ref()
            .expect("params_buffer built before bind group");
        gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("bindless_textures"),
            layout: &self.layout,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::TextureViewArray(views),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::Sampler(&self.sampler),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 2,
                    resource: params_buffer.as_entire_binding(),
                },
            ],
        })
    }
}
