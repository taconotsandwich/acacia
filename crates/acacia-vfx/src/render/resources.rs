use std::collections::HashMap;

use acacia_core::{AssetId, Entity, Resource};
use acacia_gpu::GpuDevice;
use acacia_shader::{ShaderError, ShaderLibrary};

use crate::events::ParticleDimension;

use super::draw_ring::DrawUniformRing;
use super::gpu_draw::{GpuDrawEntry, GpuPipelinesState};
use super::targets::{
    UNIT_QUAD_INDICES, UNIT_QUAD_VERTICES, draw_bind_group_layout, texture_bind_group_layout, view_bind_group_layout,
};
use super::view::create_default_white_texture;

// ---------------------------------------------------------------------------
// Cached GPU resources
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, PartialOrd, Ord)]
pub(super) struct EmitterKey {
    pub(super) entity: Entity,
    pub(super) view: std::cmp::Reverse<ParticleDimension>,
    /// Whether the key names the node's GPU system of this dimension rather
    /// than its CPU one: a node may carry both.
    pub(super) gpu: bool,
    /// Which of the emitter's particle buffers this key names: `None` for the
    /// emitter's own particles, `Some(i)` for its `i`-th sub-emitter.
    pub(super) sub: Option<u32>,
}

impl EmitterKey {
    /// The same buffer of the node's GPU system.
    pub(super) fn on_gpu(self) -> Self {
        Self { gpu: true, ..self }
    }

    pub(super) fn new(entity: Entity, dimension: ParticleDimension) -> Self {
        Self {
            entity,
            view: std::cmp::Reverse(dimension),
            gpu: false,
            sub: None,
        }
    }

    pub(super) fn with_sub(self, index: u32) -> Self {
        Self {
            sub: Some(index),
            ..self
        }
    }
}

/// Cached GPU resources shared across all particle draws. Created once at
/// startup (or the first frame the GPU is available) and reused every frame.
pub struct VfxRenderResources {
    /// Group-0 (view uniform) bind group layout. Reused by [`VfxViewBuffer`].
    pub view_bgl: acacia_gpu::api::BindGroupLayout,
    /// Group-1 (texture + sampler) bind group layout, shared by every draw
    /// pipeline (`draw_gpu.wgsl`).
    pub texture_bgl: acacia_gpu::api::BindGroupLayout,
    /// Group-2 (per-emitter draw uniform, dynamic offset) layout.
    pub(super) draw_bgl: acacia_gpu::api::BindGroupLayout,
    /// This frame's per-emitter draw uniforms.
    pub(super) draw_ring: DrawUniformRing,
    /// Unit quad vertex buffer (slot 0).
    pub quad_vertex_buffer: acacia_gpu::api::Buffer,
    /// Unit quad index buffer (6 u16).
    pub quad_index_buffer: acacia_gpu::api::Buffer,
    /// Shared sampler bound at group 1 binding 1.
    pub sampler: acacia_gpu::api::Sampler,
    /// Default 1x1 white texture view used when an emitter has no resolved
    /// texture. Owned here to keep the view alive for `default_texture_bind_group`.
    #[allow(dead_code)]
    pub default_texture_view: acacia_gpu::api::TextureView,
    /// Bind group for the default white texture + sampler (group 1).
    pub default_texture_bind_group: acacia_gpu::api::BindGroup,
    /// Group-1 bind groups over the authored particle textures uploaded by
    /// [`prepare_vfx_particle_textures_system`], keyed by texture asset id.
    texture_bind_groups: HashMap<AssetId, acacia_gpu::api::BindGroup>,
    /// The draw pipelines (`draw_gpu.wgsl`), built the first frame a pool draws.
    pub(crate) gpu_pipelines: GpuPipelinesState,
    /// This frame's staged emitter pool draws.
    pub(super) gpu_draws: HashMap<EmitterKey, GpuDrawEntry>,
    /// The keys drawn this frame, in draw order (see [`compare_draws`]).
    pub(super) draw_order: Vec<EmitterKey>,
    /// Color format the pipeline was built against.
    pub(super) color_format: acacia_rhi::TextureFormat,
    /// Depth format the pipeline was built against.
    pub(super) depth_format: acacia_rhi::TextureFormat,
    /// MSAA sample count the pipeline was built against.
    pub(super) sample_count: u32,
}

impl Resource for VfxRenderResources {}

impl VfxRenderResources {
    /// Build the cached resources against the given formats / sample count.
    pub fn new(
        gpu: &GpuDevice,
        _shaders: &ShaderLibrary,
        color_format: acacia_rhi::TextureFormat,
        depth_format: acacia_rhi::TextureFormat,
        sample_count: u32,
    ) -> Result<Self, ShaderError> {
        let view_bgl = view_bind_group_layout(gpu)?;
        let texture_bgl = texture_bind_group_layout(gpu)?;
        let draw_bgl = draw_bind_group_layout(gpu)?;
        let draw_ring = DrawUniformRing::new(gpu);

        let quad_vertex_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("acacia.particles.unit_quad_vb"),
            contents: bytemuck::cast_slice(&UNIT_QUAD_VERTICES),
            usage: acacia_rhi::BufferUsages::VERTEX,
        })?;
        let quad_index_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("acacia.particles.unit_quad_ib"),
            contents: bytemuck::cast_slice(&UNIT_QUAD_INDICES),
            usage: acacia_rhi::BufferUsages::INDEX,
        })?;

        let sampler = gpu.create_sampler(&acacia_rhi::SamplerDescriptor {
            label: Some("acacia.particles.sampler".into()),
            mag_filter: acacia_core::FilterMode::Linear,
            min_filter: acacia_core::FilterMode::Linear,
            mipmap_filter: acacia_core::FilterMode::Linear,
            ..Default::default()
        })?;

        let (default_texture_view, default_texture_bind_group) =
            create_default_white_texture(gpu, &texture_bgl, &sampler)?;

        Ok(Self {
            view_bgl,
            texture_bgl,
            draw_bgl,
            draw_ring,
            quad_vertex_buffer,
            quad_index_buffer,
            sampler,
            default_texture_view,
            default_texture_bind_group,
            texture_bind_groups: HashMap::new(),
            gpu_pipelines: GpuPipelinesState::default(),
            gpu_draws: HashMap::new(),
            draw_order: Vec::new(),
            color_format,
            depth_format,
            sample_count,
        })
    }

    /// True if the cached pipeline still matches the requested formats /
    /// sample count. The lazy-init system rebuilds when this is false.
    pub fn matches(
        &self,
        color_format: acacia_rhi::TextureFormat,
        depth_format: acacia_rhi::TextureFormat,
        sample_count: u32,
    ) -> bool {
        self.color_format == color_format && self.depth_format == depth_format && self.sample_count == sample_count
    }

    /// The `@group(1)` bind group an emitter's draw must bind, given the
    /// `texture` its effect authored: that texture's own bind group once its
    /// image has been uploaded, otherwise the shared default 1x1 white.
    ///
    /// An effect whose texture is still loading keeps drawing (white) rather
    /// than dropping out of the frame. Shared with the GPU indirect path, whose
    /// pipeline reuses this crate's texture bind-group layout.
    pub(crate) fn texture_bind_group(&self, texture: Option<AssetId>) -> &acacia_gpu::api::BindGroup {
        select_texture_bind_group(texture, &self.texture_bind_groups, &self.default_texture_bind_group)
    }

    /// True iff a bind group over `texture` has already been built against this
    /// build's layout + sampler.
    pub(super) fn has_texture_bind_group(&self, texture: AssetId) -> bool {
        self.texture_bind_groups.contains_key(&texture)
    }

    /// Drop the cached bind group over an evicted particle texture.
    pub(super) fn remove_texture_bind_group(&mut self, texture: AssetId) {
        self.texture_bind_groups.remove(&texture);
    }

    /// Build and cache the `@group(1)` bind group over an uploaded particle
    /// texture `view`, so emitters authoring `texture` sample it from the next
    /// draw on. A failure leaves the id uncached, so the emitter keeps the
    /// default white and the build is retried next frame.
    pub(super) fn insert_texture_bind_group(
        &mut self,
        gpu: &GpuDevice,
        texture: AssetId,
        view: &acacia_gpu::api::TextureView,
    ) {
        let built = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.particles.texture_bg"),
            layout: &self.texture_bgl,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::TextureView(view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        match built {
            Ok(bind_group) => {
                self.texture_bind_groups.insert(texture, bind_group);
            }
            Err(error) => tracing::warn!(%error, "failed to bind a particle texture"),
        }
    }
}

/// The cached texture binding a draw selects for an emitter: the entry built for
/// the texture its effect `authored` once that texture is on the GPU, otherwise
/// the shared `default` (1x1 white). An authored-but-not-yet-uploaded texture
/// falls back to the default rather than skipping the emitter.
///
/// Generic over the binding type and free of any GPU handle, so the selection
/// both draw loops depend on is unit-testable without a device.
pub(super) fn select_texture_bind_group<'a, T>(
    authored: Option<AssetId>,
    built: &'a HashMap<AssetId, T>,
    default: &'a T,
) -> &'a T {
    authored.and_then(|texture| built.get(&texture)).unwrap_or(default)
}
