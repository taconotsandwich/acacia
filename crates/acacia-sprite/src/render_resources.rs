//! `SpriteRenderResources` — cached GPU pipeline + bind group layouts +
//! shared unit quad VBO/IBO, created once per device.
//!
//! Bootstrapped lazily by `prepare_sprite_render_resources_system` during
//! `Phase::PreRender`. When the system runs without `GpuDevice` present
//! (e.g. headless tests that don't init the GPU) it's a silent no-op, so
//! `SpriteRenderPlugin` is safe to bundle into every build.

use acacia_app::App;
use acacia_ecs::Resource;
use acacia_gpu::GpuDevice;
use acacia_render::target_settings::RenderTargetSettings;
use bytemuck::cast_slice;
use wgpu::util::DeviceExt;

use crate::pipeline::{
    atlas_bind_group_layout, compile_sprite_shader, create_sprite_pipeline, view_bind_group_layout,
    SpritePipelineDescriptor, UNIT_QUAD_INDICES, UNIT_QUAD_VERTICES,
};
use crate::sprite_asset::AlphaMode;

/// GPU resources shared across all sprite draws this frame. Cached once at
/// startup (or first frame the GPU is available); reused every frame.
pub struct SpriteRenderResources {
    pub shader: wgpu::ShaderModule,
    pub view_bgl: wgpu::BindGroupLayout,
    pub atlas_bgl: wgpu::BindGroupLayout,
    pipeline_premul: wgpu::RenderPipeline,
    pipeline_straight: wgpu::RenderPipeline,
    /// Unit quad vertex buffer (slot 0). 4 `SpriteQuadVertex`s.
    pub quad_vertex_buffer: wgpu::Buffer,
    /// Unit quad index buffer. 6 `u16`s.
    pub quad_index_buffer: wgpu::Buffer,
    /// Shared sampler bound at group 1 binding 1 of every atlas bind group.
    /// Linear filtering; per-atlas filter mode selection lands later.
    pub sampler: wgpu::Sampler,
    /// Color format the pipelines were built against. Stored so callers can
    /// detect (and refuse) target-format mismatches at render time.
    pub color_format: wgpu::TextureFormat,
    /// MSAA sample count the pipelines were built against.
    pub sample_count: u32,
}

impl Resource for SpriteRenderResources {}

impl SpriteRenderResources {
    /// Build resources against the given `RenderTargetSettings`. Color format
    /// defaults to `hdr_format` (the 3D side's HDR target) so sprites can
    /// composite cleanly into a mixed 2D+3D pipeline; standalone 2D projects
    /// targeting the swapchain directly should use [`Self::with_color_format`].
    ///
    /// **Re-creation contract**: pipelines are built against a fixed
    /// `(color_format, sample_count)` pair. If `RenderTargetSettings` change
    /// at runtime (e.g. MSAA toggle), the resource must be rebuilt — the
    /// lazy-init system detects this via the `color_format` / `sample_count`
    /// fields and reconstructs automatically.
    pub fn new(gpu: &GpuDevice, settings: &RenderTargetSettings) -> Self {
        Self::with_color_format(gpu, settings, settings.hdr_format)
    }

    /// Like [`Self::new`] but uses a caller-chosen output color format. Used
    /// by standalone 2D projects (which target the swapchain format
    /// directly, e.g. `Rgba8UnormSrgb`) and by tests that render to an
    /// offscreen target.
    pub fn with_color_format(
        gpu: &GpuDevice,
        settings: &RenderTargetSettings,
        color_format: wgpu::TextureFormat,
    ) -> Self {
        let device = gpu.device();
        let shader = compile_sprite_shader(device);
        let view_bgl = view_bind_group_layout(device);
        let atlas_bgl = atlas_bind_group_layout(device);
        let sample_count = settings.valid_sample_count();

        let pipeline_premul = create_sprite_pipeline(
            device,
            &shader,
            &view_bgl,
            &atlas_bgl,
            SpritePipelineDescriptor {
                color_format,
                sample_count,
                alpha_mode: AlphaMode::Premultiplied,
            },
        );
        let pipeline_straight = create_sprite_pipeline(
            device,
            &shader,
            &view_bgl,
            &atlas_bgl,
            SpritePipelineDescriptor {
                color_format,
                sample_count,
                alpha_mode: AlphaMode::Straight,
            },
        );

        let quad_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("acacia.sprite.unit_quad_vb"),
            contents: cast_slice(&UNIT_QUAD_VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let quad_index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("acacia.sprite.unit_quad_ib"),
            contents: cast_slice(&UNIT_QUAD_INDICES),
            usage: wgpu::BufferUsages::INDEX,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("acacia.sprite.sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        Self {
            shader,
            view_bgl,
            atlas_bgl,
            pipeline_premul,
            pipeline_straight,
            quad_vertex_buffer,
            quad_index_buffer,
            sampler,
            color_format,
            sample_count,
        }
    }

    /// Pick the render pipeline matching the atlas's alpha mode.
    pub fn pipeline_for(&self, alpha_mode: AlphaMode) -> &wgpu::RenderPipeline {
        match alpha_mode {
            AlphaMode::Premultiplied => &self.pipeline_premul,
            AlphaMode::Straight => &self.pipeline_straight,
        }
    }

    /// True if the cached pipelines match `target_format` and the sample
    /// count in `settings`. The lazy-init system uses this to detect a
    /// stale cache after a runtime `RenderTargetSettings` change.
    pub fn matches(
        &self,
        target_format: wgpu::TextureFormat,
        settings: &RenderTargetSettings,
    ) -> bool {
        self.color_format == target_format && self.sample_count == settings.valid_sample_count()
    }
}

/// EarlyUpdate system: if `SpriteRenderResources` is missing or stale (the
/// cached color format or sample count no longer matches the current frame
/// target / `RenderTargetSettings`), rebuild it. Idempotent and cheap once
/// the cache is fresh — a single `matches()` check after the initial probe.
///
/// Format selection: prefers the active `FrameTarget` format (the swapchain
/// on a windowed runtime) so a 2D-only pipeline whose `SpriteRenderFeature`
/// writes to `"swapchain"` ends up with a pipeline matching the actual color
/// attachment. Falls back to `RenderTargetSettings.hdr_format` for headless
/// builds (tests, server, editor offscreen) where no swapchain exists yet.
pub fn prepare_sprite_render_resources_system(world: &mut acacia_ecs::world::World) {
    let Some(settings) = world.get_resource::<RenderTargetSettings>().copied() else {
        // Without target settings we can't know the format; defer until
        // `RenderGraphPlugin` (which inserts `RenderTargetSettings`) is
        // available.
        return;
    };
    let target_format = world
        .get_resource::<acacia_render::FrameTarget>()
        .map(|ft| ft.format)
        .unwrap_or(settings.hdr_format);

    if let Some(existing) = world.get_resource::<SpriteRenderResources>() {
        if existing.matches(target_format, &settings) {
            return;
        }
    }

    let Some(gpu) = world.get_resource::<GpuDevice>() else {
        return;
    };
    let resources = SpriteRenderResources::with_color_format(gpu, &settings, target_format);
    world.insert_resource(resources);
}

/// Helper to register the lazy-init system. Called from `SpriteRenderPlugin`.
///
/// Runs in `Phase::EarlyUpdate` (before `PreRender` where the render-graph
/// compile happens) so the resource is in place before any sprite feature
/// reads it. `EarlyUpdate` is also less contended than `PreRender`, which
/// already holds transform-propagation + camera-sync + draw-list-collect.
pub(crate) fn register_lazy_init_system(app: &mut App) {
    app.add_exclusive_system(
        acacia_ecs::Phase::EarlyUpdate,
        prepare_sprite_render_resources_system,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;

    #[test]
    fn lazy_init_no_op_without_gpu() {
        let mut world = World::new();
        prepare_sprite_render_resources_system(&mut world);
        assert!(world.get_resource::<SpriteRenderResources>().is_none());
    }
}
