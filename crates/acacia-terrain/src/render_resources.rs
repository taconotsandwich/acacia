//! `TerrainRenderResources` — lazily-built GPU pipelines + bind group
//! layouts + linear sampler shared by the GBuffer, shadow, and debug
//! render features.
//!
//! Spec the design notes §11 (shaders) and §5 (render passes). The
//! G-buffer and shadow pipelines are constructed once per `(depth_format,
//! sample_count)` combination and reused frame to frame; the
//! `prepare_terrain_render_resources_system` checks for staleness
//! and rebuilds whenever the depth format or MSAA setting changes
//! (e.g. user toggles MSAA in the inspector). The debug overlay's
//! pipelines are built on first use for each output format it draws
//! into.
//!
//! Mirrors `acacia-tilemap::TilemapRenderResources` — same lazy
//! init shape, same `RenderTargetSettings` / `FrameTarget` resource
//! lookups, same `add_exclusive_system(Phase::EarlyUpdate, ...)`
//! registration.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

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
    pub(crate) forward: crate::forward::TerrainForwardPipeline,
    pub gbuffer_shader: ShaderModule,
    pub shadow_shader: ShaderModule,
    pub debug_shader: ShaderModule,
    pub view_bgl: acacia_gpu::api::BindGroupLayout,
    pub frame_ring_bgl: acacia_gpu::api::BindGroupLayout,
    pub texture_bgl: acacia_gpu::api::BindGroupLayout,
    pub gbuffer_pipeline: acacia_gpu::api::RenderPipeline,
    pub shadow_pipeline: acacia_gpu::api::RenderPipeline,
    /// The debug LOD-overlay pipelines, by the format of the output they
    /// draw into, built on first use. A failed build is kept as `None`.
    debug_pipelines: Mutex<HashMap<TextureFormat, Option<acacia_gpu::api::RenderPipeline>>>,
    /// Linear sampler bound at every group 2 sampler slot. Per-tile
    /// custom filter modes would land alongside per-layer sampler
    /// overrides in a follow-up; this matches the spec default.
    pub linear_sampler: Sampler,
    pub gbuffer_targets: GBufferTargets,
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
    /// Build a fresh cache for the depth format and sample count of
    /// `settings`.
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let forward = crate::forward::TerrainForwardPipeline::new(gpu, shaders)?;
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
            forward,
            gbuffer_shader,
            shadow_shader,
            debug_shader,
            view_bgl,
            frame_ring_bgl,
            texture_bgl,
            gbuffer_pipeline,
            shadow_pipeline,
            debug_pipelines: Mutex::new(HashMap::new()),
            linear_sampler,
            gbuffer_targets,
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

    /// True when the cached pipelines match the depth format and sample
    /// count of `settings`. The lazy-init system uses this to detect a
    /// stale cache after a runtime `RenderTargetSettings` change (MSAA
    /// toggle).
    pub fn matches(&self, settings: &RenderTargetSettings) -> bool {
        self.gbuffer_targets.depth_format == settings.depth_format
            && self.gbuffer_targets.sample_count == settings.sample_count()
    }

    /// The debug LOD-overlay pipeline that draws into an output of
    /// `color_format`, or `None` when one cannot be built for it.
    pub fn debug_pipeline_for(
        &self,
        gpu: &GpuDevice,
        color_format: TextureFormat,
    ) -> Option<acacia_gpu::api::RenderPipeline> {
        let mut pipelines = self
            .debug_pipelines
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        pipelines
            .entry(color_format)
            .or_insert_with(|| {
                create_debug_pipeline(
                    gpu,
                    &self.debug_shader,
                    &self.view_bgl,
                    &self.frame_ring_bgl,
                    &self.texture_bgl,
                    color_format,
                )
                .inspect_err(|error| {
                    tracing::error!(
                        %error,
                        ?color_format,
                        "failed to build a terrain debug pipeline"
                    );
                })
                .ok()
            })
            .clone()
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
        let resolution = crate::grid_mesh::rendered_base_resolution(base_resolution);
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
pub fn prepare_terrain_render_resources_system(world: &mut acacia_ecs::world::World) {
    let Some(settings) = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
    else {
        return;
    };

    if let Some(existing) = world.get_resource::<TerrainRenderResources>() {
        if existing.matches(&settings) {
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
        TerrainRenderResources::new(&gpu, &shaders, &settings)
    };
    match result {
        Ok(resources) => world.insert_resource(resources),
        Err(error) => tracing::error!(%error, "failed to initialize terrain render resources"),
    }
}

/// Add the lazy-init system to the app schedule. Called by
/// `TerrainRenderPlugin3D`.
pub fn register_lazy_init_system(app: &mut App) {
    app.add_exclusive_system(Phase::EarlyUpdate, prepare_terrain_render_resources_system);
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/render_resources/mod.rs"]
mod tests;
