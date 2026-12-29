//! `SpriteRenderResources` — cached GPU pipeline + bind group layouts +
//! shared unit quad VBO/IBO, created once per device.
//!
//! Bootstrapped lazily by `prepare_sprite_render_resources_system` during
//! `Phase::PreRender`. When the system runs without `GpuDevice` present
//! (e.g. headless tests that don't init the GPU) it's a silent no-op, so
//! `RenderPlugin2D` is safe to bundle into every render2d build.

pub(crate) mod pipelines;
pub(crate) mod stencil_pipelines;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use acacia_app::App;
use acacia_ecs::Resource;
use acacia_gpu::{GpuDevice, GpuError, GpuTextureId, TextureStore};
use acacia_render::target_settings::RenderTargetSettings;
use acacia_render::{AcaciaRenderer, FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, PipelineSlot};
use acacia_rhi::{GraphicsFeatures, TextureDescriptor, TextureDimension};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache, TargetPipelines};
use bytemuck::cast_slice;

use crate::gpu_cull::{SpriteCullPipelines, bindless_capacities};
use crate::pipeline::{
    SpriteTargetSpace, UNIT_QUAD_INDICES, UNIT_QUAD_VERTICES, atlas_bind_group_layout,
    bindless_atlas_bind_group_layout, view_bind_group_layout,
};
#[cfg(feature = "lighting-2d")]
use crate::pipeline::{bindless_normal_bind_group_layout, normal_bind_group_layout};
use crate::render_feature::SPRITE_COLOR_TARGET;

/// A colour format, the depth format, if any, the sample count and the light
/// of the target sprites are drawn into.
type SpritePipelineTarget = (
    acacia_rhi::TextureFormat,
    Option<acacia_rhi::TextureFormat>,
    u32,
    SpriteTargetSpace,
);

type SpriteStencilTarget = (acacia_rhi::TextureFormat, u32, SpriteTargetSpace);

pub(crate) use stencil_pipelines::SpriteStencilPipelines;

/// The sprite pipelines that draw into one colour format.
#[derive(Clone)]
pub struct SpritePipelines {
    premul: acacia_gpu::api::RenderPipeline,
    straight: acacia_gpu::api::RenderPipeline,
    bindless: Option<acacia_gpu::api::RenderPipeline>,
    #[cfg(feature = "lighting-2d")]
    premul_lit: acacia_gpu::api::RenderPipeline,
    #[cfg(feature = "lighting-2d")]
    straight_lit: acacia_gpu::api::RenderPipeline,
    #[cfg(feature = "lighting-2d")]
    bindless_lit: Option<acacia_gpu::api::RenderPipeline>,
    fill: acacia_gpu::api::RenderPipeline,
    #[cfg(feature = "lighting-2d")]
    fill_lit: acacia_gpu::api::RenderPipeline,
}

#[derive(Clone, Copy)]
struct SpritePipelineLayouts<'a> {
    view: &'a acacia_gpu::api::BindGroupLayout,
    atlas: &'a acacia_gpu::api::BindGroupLayout,
    bindless_atlas: Option<&'a acacia_gpu::api::BindGroupLayout>,
    #[cfg(feature = "lighting-2d")]
    normal: &'a acacia_gpu::api::BindGroupLayout,
    #[cfg(feature = "lighting-2d")]
    bindless_normal: Option<&'a acacia_gpu::api::BindGroupLayout>,
    #[cfg(feature = "lighting-2d")]
    lighting: &'a acacia_gpu::api::BindGroupLayout,
}

/// GPU resources shared across all sprite draws this frame. Cached once at
/// startup (or first frame the GPU is available); reused every frame.
pub struct SpriteRenderResources {
    pub view_bgl: acacia_gpu::api::BindGroupLayout,
    pub atlas_bgl: acacia_gpu::api::BindGroupLayout,
    pub(crate) bindless_atlas_bgl: Option<acacia_gpu::api::BindGroupLayout>,
    pub(crate) bindless_atlas_capacity: u32,
    pub(crate) bindless_normal_capacity: u32,
    pub(crate) supports_first_instance: bool,
    pub(crate) cull_pipelines: SpriteCullPipelines,
    pub(crate) fallback_atlas_texture: GpuTextureId,
    #[cfg(feature = "lighting-2d")]
    pub normal_bgl: acacia_gpu::api::BindGroupLayout,
    #[cfg(feature = "lighting-2d")]
    pub(crate) bindless_normal_bgl: Option<acacia_gpu::api::BindGroupLayout>,
    #[cfg(feature = "lighting-2d")]
    pub(crate) lighting_bgl: acacia_gpu::api::BindGroupLayout,
    /// The pipelines for a single-sampled [`Self::color_format`] target with
    /// no depth.
    pipelines: SpritePipelines,
    /// Pipelines for the other targets cameras render into, by colour and
    /// depth format, sample count and light.
    other_targets: Mutex<TargetPipelines<SpritePipelineTarget, SpritePipelines>>,
    /// Stencil-enabled pipelines built on demand for `Camera2D` passes that
    /// carry active [`crate::SpriteMask`] or masked draws.
    stencil_targets: Mutex<TargetPipelines<SpriteStencilTarget, SpriteStencilPipelines>>,
    /// Unit quad vertex buffer (slot 0). 4 `SpriteQuadVertex`s.
    pub quad_vertex_buffer: acacia_gpu::api::Buffer,
    /// Unit quad index buffer. 6 `u16`s.
    pub quad_index_buffer: acacia_gpu::api::Buffer,
    /// Shared nearest-neighbour sampler for `FilterMode::Nearest` atlases and their normal maps.
    pub nearest_sampler: acacia_gpu::api::Sampler,
    /// Shared bilinear sampler for `FilterMode::Linear` atlases and their normal maps.
    pub linear_sampler: acacia_gpu::api::Sampler,
    /// Color format the frame's pipelines were built against. The lazy-init
    /// system rebuilds the resources when the frame target's format changes.
    pub color_format: acacia_rhi::TextureFormat,
    #[cfg(feature = "lighting-2d")]
    pub default_normal_texture: GpuTextureId,
    atlas_bind_groups: Mutex<HashMap<(GpuTextureId, acacia_core::FilterMode), acacia_gpu::api::BindGroup>>,
    #[cfg(feature = "lighting-2d")]
    normal_bind_groups: Mutex<HashMap<(GpuTextureId, acacia_core::FilterMode), acacia_gpu::api::BindGroup>>,
}

impl Resource for SpriteRenderResources {}

impl SpriteRenderResources {
    /// Build resources for one output color format and register the neutral
    /// normal-map texture in the supplied texture store.
    ///
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        color_format: acacia_rhi::TextureFormat,
        textures: &mut TextureStore,
    ) -> Result<Self, ShaderError> {
        Self::build_inner(gpu, shaders, color_format, textures)
    }

    fn build_inner(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        color_format: acacia_rhi::TextureFormat,
        textures: &mut TextureStore,
    ) -> Result<Self, ShaderError> {
        let view_bgl = view_bind_group_layout(gpu)?;
        let atlas_bgl = atlas_bind_group_layout(gpu)?;
        let (bindless_atlas_capacity, bindless_normal_capacity) = bindless_capacities(
            gpu.features(),
            gpu.limits().max_binding_array_sampled_image_elements_per_shader_stage,
        );
        let supports_first_instance = gpu.features().contains(GraphicsFeatures::INDIRECT_FIRST_INSTANCE);
        let bindless_atlas_bgl = if bindless_atlas_capacity > 0 {
            Some(bindless_atlas_bind_group_layout(gpu, bindless_atlas_capacity)?)
        } else {
            None
        };
        #[cfg(feature = "lighting-2d")]
        let normal_bgl = normal_bind_group_layout(gpu)?;
        #[cfg(feature = "lighting-2d")]
        let bindless_normal_bgl = if bindless_normal_capacity > 0 {
            Some(bindless_normal_bind_group_layout(gpu, bindless_normal_capacity)?)
        } else {
            None
        };
        #[cfg(feature = "lighting-2d")]
        let lighting_bgl = crate::render_feature::world_lighting::layout(gpu)?;
        let cull_pipelines = SpriteCullPipelines::new(gpu, shaders)?;
        let pipelines = SpritePipelines::new(
            gpu,
            shaders,
            SpritePipelineLayouts {
                view: &view_bgl,
                atlas: &atlas_bgl,
                bindless_atlas: bindless_atlas_bgl.as_ref(),
                #[cfg(feature = "lighting-2d")]
                normal: &normal_bgl,
                #[cfg(feature = "lighting-2d")]
                bindless_normal: bindless_normal_bgl.as_ref(),
                #[cfg(feature = "lighting-2d")]
                lighting: &lighting_bgl,
            },
            color_format,
            1,
            None,
            SpriteTargetSpace::Display,
        )?;

        let quad_vertex_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("acacia.render2d.unit_quad_vb"),
            contents: cast_slice(&UNIT_QUAD_VERTICES),
            usage: acacia_rhi::BufferUsages::VERTEX,
        })?;
        let quad_index_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("acacia.render2d.unit_quad_ib"),
            contents: cast_slice(&UNIT_QUAD_INDICES),
            usage: acacia_rhi::BufferUsages::INDEX,
        })?;

        let nearest_sampler = gpu.create_sampler(&acacia_rhi::SamplerDescriptor {
            label: Some("acacia.render2d.nearest_sampler".into()),
            mag_filter: acacia_core::FilterMode::Nearest,
            min_filter: acacia_core::FilterMode::Nearest,
            mipmap_filter: acacia_core::FilterMode::Nearest,
            ..Default::default()
        })?;
        let linear_sampler = gpu.create_sampler(&acacia_rhi::SamplerDescriptor {
            label: Some("acacia.render2d.linear_sampler".into()),
            mag_filter: acacia_core::FilterMode::Linear,
            min_filter: acacia_core::FilterMode::Linear,
            mipmap_filter: acacia_core::FilterMode::Linear,
            ..Default::default()
        })?;

        let fallback_atlas_texture = create_fallback_atlas_texture(gpu, textures)?;
        #[cfg(feature = "lighting-2d")]
        let default_normal_texture = create_default_normal_texture(gpu, textures)?;

        Ok(Self {
            view_bgl,
            atlas_bgl,
            bindless_atlas_bgl,
            bindless_atlas_capacity,
            bindless_normal_capacity,
            supports_first_instance,
            cull_pipelines,
            fallback_atlas_texture,
            #[cfg(feature = "lighting-2d")]
            normal_bgl,
            #[cfg(feature = "lighting-2d")]
            bindless_normal_bgl,
            #[cfg(feature = "lighting-2d")]
            lighting_bgl,
            pipelines,
            other_targets: Mutex::default(),
            stencil_targets: Mutex::default(),
            quad_vertex_buffer,
            quad_index_buffer,
            nearest_sampler,
            linear_sampler,
            color_format,
            #[cfg(feature = "lighting-2d")]
            default_normal_texture,
            atlas_bind_groups: Mutex::new(HashMap::new()),
            #[cfg(feature = "lighting-2d")]
            normal_bind_groups: Mutex::new(HashMap::new()),
        })
    }

    pub fn sampler(&self, filter_mode: acacia_core::FilterMode) -> &acacia_gpu::api::Sampler {
        match filter_mode {
            acacia_core::FilterMode::Nearest => &self.nearest_sampler,
            acacia_core::FilterMode::Linear => &self.linear_sampler,
        }
    }

    pub fn atlas_bind_group(
        &self,
        gpu: &GpuDevice,
        atlas_texture: GpuTextureId,
        filter_mode: acacia_core::FilterMode,
        atlas_view: &acacia_gpu::api::TextureView,
    ) -> Result<acacia_gpu::api::BindGroup, GpuError> {
        let key = (atlas_texture, filter_mode);
        let mut cache = self
            .atlas_bind_groups
            .lock()
            .expect("sprite atlas bind-group cache poisoned");
        if let Some(bind_group) = cache.get(&key) {
            return Ok(bind_group.clone());
        }
        let bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.render2d.atlas_bg"),
            layout: &self.atlas_bgl,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::TextureView(atlas_view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::Sampler(self.sampler(filter_mode)),
                },
            ],
        })?;
        cache.insert(key, bind_group.clone());
        Ok(bind_group)
    }

    #[cfg(feature = "lighting-2d")]
    pub fn normal_bind_group(
        &self,
        gpu: &GpuDevice,
        normal_texture: GpuTextureId,
        filter_mode: acacia_core::FilterMode,
        normal_view: &acacia_gpu::api::TextureView,
    ) -> Result<acacia_gpu::api::BindGroup, GpuError> {
        let key = (normal_texture, filter_mode);
        let mut cache = self
            .normal_bind_groups
            .lock()
            .expect("sprite normal bind-group cache poisoned");
        if let Some(bind_group) = cache.get(&key) {
            return Ok(bind_group.clone());
        }
        let bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.render2d.normal_bg"),
            layout: &self.normal_bgl,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::TextureView(normal_view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::Sampler(self.sampler(filter_mode)),
                },
            ],
        })?;
        cache.insert(key, bind_group.clone());
        Ok(bind_group)
    }

    /// The pipelines that draw into a `color_format` target of
    /// `sample_count` samples holding `space`'s light, tested against a
    /// `depth_format` depth when one is given. Those for other targets than a
    /// single-sampled display [`Self::color_format`] with no depth, such as a
    /// camera's target texture or a multisampled 3D colour, are built from
    /// `shaders` on first use; `None` while they are compiling, without
    /// `shaders`, or when they cannot be built.
    pub fn pipelines(
        &self,
        gpu: &GpuDevice,
        shaders: Option<&ShaderLibrary>,
        color_format: acacia_rhi::TextureFormat,
        sample_count: u32,
        depth_format: Option<acacia_rhi::TextureFormat>,
        space: SpriteTargetSpace,
    ) -> Option<SpritePipelines> {
        let target = (color_format, depth_format, sample_count, space);
        if target == (self.color_format, None, 1, SpriteTargetSpace::Display) {
            return Some(self.pipelines.clone());
        }
        let mut targets = self.other_targets.lock().expect("sprite pipeline cache poisoned");
        let layouts = SpritePipelineLayouts {
            view: &self.view_bgl,
            atlas: &self.atlas_bgl,
            bindless_atlas: self.bindless_atlas_bgl.as_ref(),
            #[cfg(feature = "lighting-2d")]
            normal: &self.normal_bgl,
            #[cfg(feature = "lighting-2d")]
            bindless_normal: self.bindless_normal_bgl.as_ref(),
            #[cfg(feature = "lighting-2d")]
            lighting: &self.lighting_bgl,
        };
        targets.get_or_build(
            target,
            || {
                let shaders = shaders.ok_or(GpuError::PipelineNotReady)?;
                SpritePipelines::new(gpu, shaders, layouts, color_format, sample_count, depth_format, space)
            },
            |error| {
                tracing::error!(
                    %error,
                    ?color_format,
                    sample_count,
                    "failed to build sprite pipelines"
                );
            },
        )
    }

    /// Stencil-enabled sprite pipelines for a `Camera2D` pass carrying the
    /// [`crate::SPRITE_STENCIL_FORMAT`] attachment. Built lazily on first use.
    pub(crate) fn stencil_pipelines(
        &self,
        gpu: &GpuDevice,
        shaders: Option<&ShaderLibrary>,
        color_format: acacia_rhi::TextureFormat,
        sample_count: u32,
        space: SpriteTargetSpace,
    ) -> Option<SpriteStencilPipelines> {
        let target = (color_format, sample_count, space);
        let mut targets = self
            .stencil_targets
            .lock()
            .expect("sprite stencil pipeline cache poisoned");
        let layouts = SpritePipelineLayouts {
            view: &self.view_bgl,
            atlas: &self.atlas_bgl,
            bindless_atlas: self.bindless_atlas_bgl.as_ref(),
            #[cfg(feature = "lighting-2d")]
            normal: &self.normal_bgl,
            #[cfg(feature = "lighting-2d")]
            bindless_normal: self.bindless_normal_bgl.as_ref(),
            #[cfg(feature = "lighting-2d")]
            lighting: &self.lighting_bgl,
        };
        targets.get_or_build(
            target,
            || {
                let shaders = shaders.ok_or(GpuError::PipelineNotReady)?;
                SpriteStencilPipelines::new(gpu, shaders, layouts, color_format, sample_count, space)
            },
            |error| {
                tracing::error!(
                    %error,
                    ?color_format,
                    sample_count,
                    "failed to build stencil sprite pipelines"
                );
            },
        )
    }

    /// True if the cached pipelines match `target_format`. The lazy-init
    /// system uses this to detect a stale cache after the frame target's
    /// format changed.
    pub fn matches(&self, target_format: acacia_rhi::TextureFormat) -> bool {
        self.color_format == target_format
    }
}

/// PreRender system: if `SpriteRenderResources` is missing or stale (the
/// cached color format no longer matches the current frame target /
/// `RenderTargetSettings`), rebuild it. Idempotent and cheap once the cache
/// is fresh — a single `matches()` check after the initial probe.
///
/// Format selection: prefers the active `FrameTarget` format (the swapchain
/// on a windowed runtime) so a 2D-only pipeline whose `AcaciaSpritesFeature`
/// writes to `"swapchain"` ends up with a pipeline matching the actual color
/// attachment. Falls back to `RenderTargetSettings.hdr_format` for headless
/// builds (tests, server, editor offscreen) where no swapchain exists yet.
pub fn prepare_sprite_render_resources_system(world: &mut acacia_ecs::world::World) {
    let Some(settings) = world.get_resource::<RenderTargetSettings>().map(|settings| *settings) else {
        // Without target settings we can't know the format; defer until
        // `RenderCorePlugin` (which inserts `RenderTargetSettings`) is
        // available.
        return;
    };
    let target_format = sprite_target_format(world, &settings);

    if let Some(existing) = world.get_resource::<SpriteRenderResources>()
        && existing.matches(target_format)
    {
        return;
    }

    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }
    let Some(shaders) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| Arc::clone(cache.library()))
    else {
        return;
    };

    let Some(mut textures) = world.remove_resource::<TextureStore>() else {
        return;
    };
    let resources = {
        let gpu = world.get_resource::<GpuDevice>().unwrap();
        SpriteRenderResources::new(&gpu, &shaders, target_format, &mut textures)
    };
    world.insert_resource(textures);
    match resources {
        Ok(resources) => world.insert_resource(resources),
        Err(error) if error.is_pipeline_not_ready() => {}
        Err(error) => tracing::error!(%error, "failed to initialize sprite render resources"),
    }
}

fn sprite_target_format(
    world: &acacia_ecs::world::World,
    settings: &RenderTargetSettings,
) -> acacia_rhi::TextureFormat {
    if let Some(pipeline) = world.get_resource::<AcaciaRenderer>()
        && let Some(feature) = pipeline
            .feature_info()
            .into_iter()
            .find(|feature| feature.id == "acacia::sprites")
    {
        if feature
            .produces
            .iter()
            .any(|slot| matches!(slot, PipelineSlot::Color(name) if name == "ldr"))
        {
            return settings.ldr_format;
        }
        if feature
            .produces
            .iter()
            .any(|slot| matches!(slot, PipelineSlot::Color(name) if name == "hdr"))
        {
            return settings.hdr_format;
        }
        if feature
            .produces
            .iter()
            .any(|slot| matches!(slot, PipelineSlot::Color(name) if name == SPRITE_COLOR_TARGET))
        {
            return settings.hdr_format;
        }
        if feature
            .produces
            .iter()
            .any(|slot| matches!(slot, PipelineSlot::Color(name) if name == FRAME_TARGET_GRAPH_OUTPUT))
        {
            return world
                .get_resource::<FrameTarget>()
                .map(|ft| ft.format)
                .unwrap_or(settings.hdr_format);
        }
    }

    world
        .get_resource::<FrameTarget>()
        .map(|ft| ft.format)
        .unwrap_or(settings.hdr_format)
}

/// Allocate a 1×1 transparent sRGB fallback texture to fill unused bindless
/// atlas array slots.
fn create_fallback_atlas_texture(gpu: &GpuDevice, textures: &mut TextureStore) -> Result<GpuTextureId, GpuError> {
    let handle = textures.create(
        gpu,
        &TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8UnormSrgb,
            acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
        )
        .with_label("acacia.render2d.fallback_atlas"),
    );
    textures.write(
        gpu,
        handle,
        &[0u8, 0, 0, 0],
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        acacia_rhi::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    )?;
    Ok(handle)
}

/// Allocate a 1×1 neutral normal texture in `textures` and return its
/// handle. Texel `(128, 128, 255, 255)` decodes to tangent-space normal
/// `(0, 0, 1)` after the shader's `(c * 2 - 1)` unpack.
///
/// `Rgba8Unorm` (not sRGB): normals encode linearly. Setting the texture as
/// `Rgba8UnormSrgb` would gamma-decode the bytes and produce a non-unit
/// normal.
#[cfg(feature = "lighting-2d")]
fn create_default_normal_texture(gpu: &GpuDevice, textures: &mut TextureStore) -> Result<GpuTextureId, GpuError> {
    let handle = textures.create(
        gpu,
        &TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
        )
        .with_label("acacia.render2d.default_normal"),
    );
    textures.write(
        gpu,
        handle,
        &[128u8, 128, 255, 255],
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        acacia_rhi::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    )?;
    Ok(handle)
}

/// Helper to register the lazy-init system. Called from `RenderPlugin2D`.
///
/// The current drawable is only available during rendering. Prepare before
/// the sprite view and frame data, not during simulation where FrameTarget
/// can be absent while a surface acquisition is pending.
pub(crate) fn register_lazy_init_system(app: &mut App) {
    app.add_exclusive_system(acacia_ecs::Phase::PreRender, prepare_sprite_render_resources_system);
}

#[cfg(test)]
#[path = "tests/render_resources/mod.rs"]
mod tests;
