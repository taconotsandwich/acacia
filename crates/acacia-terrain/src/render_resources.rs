//! `TerrainRenderResources` — lazily-built GPU pipelines + bind group
//! layouts + linear sampler shared by the GBuffer, shadow, and debug
//! render features.
//!
//! Spec the design notes §11 (shaders) and §5 (render passes). The
//! pipelines are constructed once per `(target_format,
//! sample_count)` combination and reused frame to frame; the
//! `prepare_terrain_render_resources_system` checks for staleness
//! and rebuilds whenever the swapchain format or MSAA setting
//! changes (e.g. user toggles MSAA in the inspector).
//!
//! Mirrors `acacia-tilemap::TilemapRenderResources` — same lazy
//! init shape, same `RenderTargetSettings` / `FrameTarget` resource
//! lookups, same `add_exclusive_system(Phase::EarlyUpdate, ...)`
//! registration.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_app::App;
use acacia_ecs::{Phase, Resource};
use acacia_gpu::api::{
    BindGroup, BindGroupLayout, BufferUsages, Sampler, SamplerDescriptor, ShaderModule,
    TextureFormat,
};
use acacia_gpu::{GpuDevice, GpuError, StreamedBuffer, StreamedBuffers};
use acacia_render::target_settings::RenderTargetSettings;
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};
use bytemuck::Zeroable;

use crate::grid_mesh::ClipmapGridMesh;
use crate::pipeline::{
    compile_debug_shader, compile_gbuffer_shader, compile_shadow_shader, create_debug_pipeline,
    create_gbuffer_pipeline, create_shadow_pipeline, frame_ring_bind_group_layout,
    terrain_texture_bind_group_layout, view_bind_group_layout, GBufferTargets, ViewUniform,
};

/// GPU resources shared across every terrain draw this frame.
///
/// The struct is lazily constructed by
/// [`prepare_terrain_render_resources_system`]; render features pull
/// it out as a `Resource` and bind the pipelines / BGLs directly.
pub struct TerrainRenderResources {
    pub gbuffer_shader: ShaderModule,
    pub shadow_shader: ShaderModule,
    pub debug_shader: ShaderModule,
    pub view_bgl: acacia_gpu::api::BindGroupLayout,
    pub frame_ring_bgl: acacia_gpu::api::BindGroupLayout,
    pub texture_bgl: acacia_gpu::api::BindGroupLayout,
    pub gbuffer_pipeline: acacia_gpu::api::RenderPipeline,
    pub shadow_pipeline: acacia_gpu::api::RenderPipeline,
    pub debug_pipeline: acacia_gpu::api::RenderPipeline,
    /// Linear sampler bound at every group 2 sampler slot. Per-tile
    /// custom filter modes would land alongside per-layer sampler
    /// overrides in a follow-up; this matches the spec default.
    pub linear_sampler: Sampler,
    pub gbuffer_targets: GBufferTargets,
    /// Format the debug LOD-overlay pipeline writes into. Mirrors
    /// the live `FrameTarget::format` so the overlay composites
    /// directly into the swapchain.
    pub debug_color_format: TextureFormat,
    /// Cache of shared clipmap grid index buffers, keyed by
    /// `base_resolution`. Built lazily by [`Self::grid_mesh_for`] on
    /// the first draw of any ring at a given resolution. Lives here
    /// (rather than as a separate Resource) so the cache shares the
    /// pipeline-cache's lazy-init / invalidate-on-format-drift
    /// lifecycle and never outlives the pipelines that consume it.
    pub grid_meshes: HashMap<u32, ClipmapGridMesh>,
    /// The view uniform (group 0) each frame hands the GPU:
    /// `prepare_terrain_view_uniform_system` streams the active
    /// camera's `ViewUniform { view_projection, camera_world }` through
    /// it, so a still camera writes nothing.
    pub(crate) view: StreamedBuffer,
    /// The bind group of the copy of `view` this frame reads. Each copy
    /// keeps its own, so a frame binds without making one.
    pub view_bind_group: BindGroup,
    /// The frame uniform of each terrain, in the order the passes draw
    /// the terrains. Every pass of a frame draws a terrain with the same
    /// frame, ring and layer uniforms, so the passes after the first find
    /// them already in the copy they get.
    pub(crate) frame_uniforms: StreamedBuffers,
    /// The ring uniforms of each terrain, one per ring at the
    /// dynamic-offset alignment.
    pub(crate) ring_uniforms: StreamedBuffers,
    /// The layer parameters of each terrain.
    pub(crate) layer_params: StreamedBuffers,
    /// The view-projection of each cascade the shadow pass draws.
    pub(crate) cascade_views: StreamedBuffers,
}

impl Resource for TerrainRenderResources {}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for TerrainRenderResources {}

#[cfg(target_arch = "wasm32")]
unsafe impl Sync for TerrainRenderResources {}

impl TerrainRenderResources {
    /// Build a fresh cache, inferring `debug_color_format` from the
    /// LDR fallback in `settings`. Use [`Self::with_debug_format`]
    /// when the swapchain format is already known (the
    /// `FrameTarget` path in the lazy-init system does this).
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        Self::with_debug_format(gpu, shaders, settings, settings.ldr_format)
    }

    /// Build a fresh cache, overriding the debug overlay's color
    /// attachment format. Constructed directly from `device` + `queue`
    /// so tests bypass the `GpuDevice` Resource wrapper.
    pub fn with_debug_format(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        settings: &RenderTargetSettings,
        debug_color_format: TextureFormat,
    ) -> Result<Self, ShaderError> {
        let gbuffer_shader = compile_gbuffer_shader(gpu, shaders)?;
        let shadow_shader = compile_shadow_shader(gpu, shaders)?;
        let debug_shader = compile_debug_shader(gpu, shaders)?;
        let view_bgl = view_bind_group_layout(gpu)?;
        let frame_ring_bgl = frame_ring_bind_group_layout(gpu)?;
        let texture_bgl = terrain_texture_bind_group_layout(gpu)?;
        // A pass that tests depth, as the G-buffer passes do, draws at the
        // sample count of the target settings.
        let gbuffer_targets = GBufferTargets {
            depth_format: settings.depth_format,
            sample_count: settings.sample_count(),
            ..GBufferTargets::default()
        };
        let gbuffer_pipeline = create_gbuffer_pipeline(
            gpu,
            &gbuffer_shader,
            &view_bgl,
            &frame_ring_bgl,
            &texture_bgl,
            gbuffer_targets,
        )?;
        let shadow_pipeline = create_shadow_pipeline(
            gpu,
            &shadow_shader,
            &view_bgl,
            &frame_ring_bgl,
            &texture_bgl,
            settings.depth_format,
        )?;
        let debug_pipeline = create_debug_pipeline(
            gpu,
            &debug_shader,
            &view_bgl,
            &frame_ring_bgl,
            &texture_bgl,
            debug_color_format,
        )?;
        let linear_sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("acacia.terrain.linear_sampler"),
            mag_filter: acacia_gpu::api::FilterMode::Linear,
            min_filter: acacia_gpu::api::FilterMode::Linear,
            mipmap_filter: acacia_gpu::api::MipmapFilterMode::Linear,
            ..Default::default()
        })?;
        let view = StreamedBuffer::new("acacia.terrain.view_uniform", BufferUsages::UNIFORM);
        let view_bind_group = stream_view_uniform(gpu, &view, &view_bgl, &ViewUniform::zeroed())?;
        Ok(Self {
            gbuffer_shader,
            shadow_shader,
            debug_shader,
            view_bgl,
            frame_ring_bgl,
            texture_bgl,
            gbuffer_pipeline,
            shadow_pipeline,
            debug_pipeline,
            linear_sampler,
            gbuffer_targets,
            debug_color_format,
            grid_meshes: HashMap::new(),
            view,
            view_bind_group,
            frame_uniforms: StreamedBuffers::new(
                "acacia.terrain.frame_uniform",
                BufferUsages::UNIFORM,
            ),
            ring_uniforms: StreamedBuffers::new(
                "acacia.terrain.ring_uniform",
                BufferUsages::UNIFORM,
            ),
            layer_params: StreamedBuffers::new(
                "acacia.terrain.layer_params_uniform",
                BufferUsages::UNIFORM,
            ),
            cascade_views: StreamedBuffers::new(
                "acacia.terrain.shadow.cascade_view_proj",
                BufferUsages::UNIFORM,
            ),
        })
    }

    /// Streams `uniform` as this frame's view and binds the copy it lands
    /// in.
    pub(crate) fn stream_view(
        &mut self,
        gpu: &GpuDevice,
        uniform: &ViewUniform,
    ) -> Result<(), GpuError> {
        self.view_bind_group = stream_view_uniform(gpu, &self.view, &self.view_bgl, uniform)?;
        Ok(())
    }

    /// True when the cached pipelines match the current debug colour
    /// format and the depth format and sample count of `settings`. The
    /// lazy-init system uses this to detect a stale cache after a
    /// runtime `RenderTargetSettings` change or a `FrameTarget`
    /// swap (MSAA toggle, swapchain reconfigure).
    pub fn matches(
        &self,
        debug_color_format: TextureFormat,
        settings: &RenderTargetSettings,
    ) -> bool {
        self.debug_color_format == debug_color_format
            && self.gbuffer_targets.depth_format == settings.depth_format
            && self.gbuffer_targets.sample_count == settings.sample_count()
    }

    /// Get (or lazily build) the shared clipmap grid index buffer for
    /// `base_resolution`. Building a fresh mesh is cheap (CPU-side
    /// index list + one `create_buffer_init` call) and only happens
    /// the first time a terrain with that resolution renders.
    ///
    /// Returns an immutable reference so callers can `set_index_buffer`
    /// without prolonging the mutable borrow into the draw loop.
    pub fn grid_mesh_for(
        &mut self,
        gpu: &GpuDevice,
        base_resolution: u32,
    ) -> Result<&ClipmapGridMesh, GpuError> {
        let resolution = base_resolution.clamp(
            crate::grid_mesh::MIN_BASE_RESOLUTION,
            crate::grid_mesh::MAX_BASE_RESOLUTION,
        );
        if let std::collections::hash_map::Entry::Vacant(entry) = self.grid_meshes.entry(resolution)
        {
            entry.insert(ClipmapGridMesh::build(gpu, resolution)?);
        }
        Ok(self
            .grid_meshes
            .get(&resolution)
            .expect("terrain grid mesh inserted above"))
    }
}

/// Streams `uniform` through `view` and returns the bind group, through
/// `layout`, of the copy it lands in.
fn stream_view_uniform(
    gpu: &GpuDevice,
    view: &StreamedBuffer,
    layout: &BindGroupLayout,
    uniform: &ViewUniform,
) -> Result<BindGroup, GpuError> {
    view.upload_bound(gpu, bytemuck::bytes_of(uniform), |buffer| {
        gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.terrain.view_bg"),
            layout,
            entries: &[acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        })
    })
}

/// `EarlyUpdate` system: if `TerrainRenderResources` is missing or
/// stale, rebuild it. Idempotent and cheap once the cache is fresh.
///
/// Prefers the active `FrameTarget::format` for the debug overlay
/// so the pipeline matches the swapchain when running standalone;
/// falls back to `RenderTargetSettings.ldr_format` for headless
/// contexts (tests, editor preview without a window).
pub fn prepare_terrain_render_resources_system(world: &mut acacia_ecs::world::World) {
    let Some(settings) = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
    else {
        return;
    };
    let debug_color_format = world
        .get_resource::<acacia_render::FrameTarget>()
        .map(|ft| ft.format)
        .unwrap_or(settings.ldr_format);

    if let Some(existing) = world.get_resource::<TerrainRenderResources>() {
        if existing.matches(debug_color_format, &settings) {
            return;
        }
    }

    let result = {
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return;
        };
        let Some(shaders) = world
            .get_resource::<ShaderVariantCache>()
            .map(|cache| Arc::clone(cache.library()))
        else {
            return;
        };
        TerrainRenderResources::with_debug_format(&gpu, &shaders, &settings, debug_color_format)
    };
    match result {
        Ok(resources) => world.insert_resource(resources),
        Err(error) => tracing::error!(%error, "failed to initialize terrain render resources"),
    }
}

/// Add the lazy-init system to the app schedule. Called by
/// `TerrainRenderPlugin`.
pub fn register_lazy_init_system(app: &mut App) {
    app.add_exclusive_system(Phase::EarlyUpdate, prepare_terrain_render_resources_system);
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/render_resources/mod.rs"]
mod tests;
