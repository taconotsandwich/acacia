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

/// Owns the bindless texture array, its sampler, layout, and bind group.
///
/// Presence of this resource (together with `GpuDrivenDraw::bindless`) opts the
/// unlit forward pass into the bindless GPU-driven draw. Absent it, every draw
/// path is byte-identical to before.
pub struct BindlessTextures {
    capacity: u32,
    sampler: wgpu::Sampler,
    layout: wgpu::BindGroupLayout,
    /// Texture views registered so far, indexed by their bindless slot. Owned
    /// here so they outlive the bind group built from them.
    views: HashMap<u32, wgpu::TextureView>,
    /// Rebuilt by `rebuild_bind_group` whenever the registered set changes.
    bind_group: Option<wgpu::BindGroup>,
}

impl Resource for BindlessTextures {}

impl BindlessTextures {
    /// Create a registry with the default capacity.
    pub fn new(gpu: &GpuDevice) -> Self {
        Self::with_capacity(gpu, DEFAULT_BINDLESS_CAPACITY)
    }

    /// Create a registry whose array can hold up to `capacity` textures.
    pub fn with_capacity(gpu: &GpuDevice, capacity: u32) -> Self {
        let capacity = capacity.max(1);
        let sampler = gpu.device().create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bindless_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let layout = gpu
            .device()
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("bindless_textures"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: Some(NonZeroU32::new(capacity).expect("capacity >= 1")),
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        Self {
            capacity,
            sampler,
            layout,
            views: HashMap::new(),
            bind_group: None,
        }
    }

    /// The bindless array capacity (number of declared slots).
    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    /// The bind group layout for group 5; passed to the bindless pipeline.
    pub fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// The current bind group, or `None` until `rebuild_bind_group` runs after
    /// at least one texture is registered.
    pub fn bind_group(&self) -> Option<&wgpu::BindGroup> {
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

    /// Register a raw `wgpu::TextureView` directly at `slot` (used by tests and
    /// callers that build views outside the `TextureStore`). Returns `false`
    /// when `slot` is out of range.
    pub fn register_view(&mut self, slot: u32, view: wgpu::TextureView) -> bool {
        if slot >= self.capacity {
            return false;
        }
        self.views.insert(slot, view);
        self.bind_group = None;
        true
    }

    /// (Re)build the group-5 bind group from the registered views and a single
    /// fallback view used for every unregistered slot.
    ///
    /// `PARTIALLY_BOUND_BINDING_ARRAY` permits trailing slots to be unbound, but
    /// shaders that index an unregistered *interior* slot are UB; binding a
    /// known fallback for every gap keeps every index well-defined. `fallback`
    /// is typically a 1x1 white texture's view.
    pub fn rebuild_bind_group(&mut self, gpu: &GpuDevice, fallback: &wgpu::TextureView) {
        // Build a dense [0, max_registered] view list so each slot resolves to
        // either its registered view or the fallback. Capping at the highest
        // registered slot keeps the bound count small while satisfying every
        // index the shader can produce for a registered material.
        let highest = self.views.keys().copied().max();
        let Some(highest) = highest else {
            // Nothing registered yet: bind a single fallback so the array is
            // non-empty and the group is valid.
            let views = [fallback];
            self.bind_group = Some(self.make_bind_group(gpu, &views));
            return;
        };
        let len = (highest + 1) as usize;
        let mut views: Vec<&wgpu::TextureView> = Vec::with_capacity(len);
        for slot in 0..len as u32 {
            match self.views.get(&slot) {
                Some(view) => views.push(view),
                None => views.push(fallback),
            }
        }
        self.bind_group = Some(self.make_bind_group(gpu, &views));
    }

    fn make_bind_group(&self, gpu: &GpuDevice, views: &[&wgpu::TextureView]) -> wgpu::BindGroup {
        gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bindless_textures"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureViewArray(views),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }
}
