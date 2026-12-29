//! `TilemapRenderResources` — cached GPU pipeline + bind group layout for
//! the tilemap renderer, plus a shared sampler for atlas binding.
//!
//! Bootstrapped lazily by `prepare_tilemap_render_resources_system` during
//! `PreRender`, after `acacia-render2d::SpriteRenderResources` — the tilemap
//! pipeline's group 0 is that resource's layout, because tilemap draws bind the
//! sprite renderer's `SpriteViewBuffer` there. Re-creates the pipeline if the
//! target color format changes (e.g. swapchain reconfigure), or if the sprite
//! renderer replaced that layout.

use std::sync::{Arc, Mutex};

use acacia_app::App;
use acacia_core::FilterMode;
use acacia_ecs::{Phase, Resource};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::target_settings::RenderTargetSettings;
use acacia_render::{AcaciaRenderer, FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, PipelineSlot};
use acacia_render2d::{
    RenderPassTarget2D, SPRITES_FEATURE_ID, SpriteMaskInteraction, SpriteRenderResources, SpriteTargetSpace,
    atlas_bind_group_layout, normal_bind_group_layout,
};
use acacia_rhi::{
    BufferDataLayout, Extent3d, Origin3d, SamplerDescriptor, TextureAspect, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages, TextureViewDescriptor,
};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache, TargetPipelines};

use crate::pipeline::{
    TilemapPipelineDescriptor, compile_tilemap_shader, create_tilemap_pipeline, info_tiles_bind_group_layout,
};

/// GPU resources shared across all tilemap draws this frame.
pub struct TilemapRenderResources {
    pub shader: acacia_gpu::api::ShaderModule,
    pub view_bgl: acacia_gpu::api::BindGroupLayout,
    pub info_tiles_bgl: acacia_gpu::api::BindGroupLayout,
    pub atlas_bgl: acacia_gpu::api::BindGroupLayout,
    pub normal_bgl: acacia_gpu::api::BindGroupLayout,
    /// The pipeline for a single-sampled [`Self::color_format`] target of
    /// display colours.
    pub pipeline: acacia_gpu::api::RenderPipeline,
    /// Nearest-neighbour sampler for `FilterMode::Nearest` tileset atlases and
    /// their companion normal maps.
    pub sampler_nearest: acacia_gpu::api::Sampler,
    /// Bilinear sampler for `FilterMode::Linear` tileset atlases and their
    /// companion normal maps.
    pub sampler_linear: acacia_gpu::api::Sampler,
    /// Fallback 1x1 neutral normal texture (`(0, 0, 1)`, linear `Rgba8Unorm`)
    /// bound at group 3 when a lit tilemap has no companion normal map.
    pub default_normal_texture: acacia_gpu::api::Texture,
    pub(crate) default_normal_bind_group: Arc<acacia_gpu::api::BindGroup>,
    pub color_format: acacia_rhi::TextureFormat,
    /// Pipelines for the other targets cameras render into, by colour format,
    /// sample count, the light they hold and whether the pass is lit.
    other_targets: Mutex<TargetPipelines<RenderPassTarget2D, acacia_gpu::api::RenderPipeline>>,
}

impl Resource for TilemapRenderResources {}

impl TilemapRenderResources {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        settings: &RenderTargetSettings,
        view_bgl: &acacia_gpu::api::BindGroupLayout,
    ) -> Result<Self, ShaderError> {
        Self::with_color_format(gpu, shaders, settings.hdr_format, view_bgl)
    }

    /// `view_bgl` is the sprite renderer's group-0 layout, not a fresh one:
    /// `submit_tilemap_draw` binds `SpriteViewBuffer`'s bind group at group 0,
    /// and a bind group is only valid for the layout object it was created
    /// from. A structurally identical layout is a different object and every
    /// tilemap draw is rejected.
    pub fn with_color_format(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        color_format: acacia_rhi::TextureFormat,
        view_bgl: &acacia_gpu::api::BindGroupLayout,
    ) -> Result<Self, ShaderError> {
        let shader = compile_tilemap_shader(gpu, shaders, Self::default_target(color_format))?;
        let view_bgl = view_bgl.clone();
        let info_tiles_bgl = info_tiles_bind_group_layout(gpu)?;
        let atlas_bgl = atlas_bind_group_layout(gpu)?;
        let normal_bgl = normal_bind_group_layout(gpu)?;
        let pipeline = create_tilemap_pipeline(
            gpu,
            &shader,
            &view_bgl,
            &info_tiles_bgl,
            &atlas_bgl,
            None,
            TilemapPipelineDescriptor {
                color_format,
                sample_count: 1,
                lit: false,
                stencil_format: None,
                mask_interaction: SpriteMaskInteraction::None,
            },
        )?;
        let sampler_nearest = gpu.create_sampler(&SamplerDescriptor {
            label: Some("acacia.tilemap.sampler_nearest".into()),
            mag_filter: FilterMode::Nearest,
            min_filter: FilterMode::Nearest,
            mipmap_filter: FilterMode::Nearest,
            ..Default::default()
        })?;
        let sampler_linear = gpu.create_sampler(&SamplerDescriptor {
            label: Some("acacia.tilemap.sampler_linear".into()),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        let (default_normal_texture, default_normal_bind_group) =
            create_default_normal_resources(gpu, &normal_bgl, &sampler_nearest)?;

        Ok(Self {
            shader,
            view_bgl,
            info_tiles_bgl,
            atlas_bgl,
            normal_bgl,
            pipeline,
            sampler_nearest,
            sampler_linear,
            default_normal_texture,
            default_normal_bind_group,
            color_format,
            other_targets: Mutex::default(),
        })
    }

    /// Sampler matching `filter_mode` for atlas and companion normal-map
    /// bindings.
    pub fn sampler(&self, filter_mode: FilterMode) -> &acacia_gpu::api::Sampler {
        match filter_mode {
            FilterMode::Nearest => &self.sampler_nearest,
            FilterMode::Linear => &self.sampler_linear,
        }
    }

    /// The single-sampled, unlit target of display colours [`Self::pipeline`]
    /// writes.
    fn default_target(color_format: acacia_rhi::TextureFormat) -> RenderPassTarget2D {
        RenderPassTarget2D {
            color_format,
            sample_count: 1,
            space: SpriteTargetSpace::Display,
            lit: false,
            stencil_format: None,
            mask_interaction: SpriteMaskInteraction::None,
        }
    }

    /// The pipeline that writes the pass `target`, or `None` while it is
    /// compiling, without `shaders` to build it from, or when it cannot be
    /// built.
    pub fn pipeline_for(
        &self,
        gpu: &GpuDevice,
        shaders: Option<&ShaderLibrary>,
        target: RenderPassTarget2D,
    ) -> Option<acacia_gpu::api::RenderPipeline> {
        if target == Self::default_target(self.color_format) {
            return Some(self.pipeline.clone());
        }
        let mut other_targets = self
            .other_targets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        other_targets.get_or_build(
            target,
            || {
                let shaders = shaders.ok_or(GpuError::PipelineNotReady)?;
                let shader = compile_tilemap_shader(gpu, shaders, target)?;
                create_tilemap_pipeline(
                    gpu,
                    &shader,
                    &self.view_bgl,
                    &self.info_tiles_bgl,
                    &self.atlas_bgl,
                    target.lit.then_some(&self.normal_bgl),
                    TilemapPipelineDescriptor {
                        color_format: target.color_format,
                        sample_count: target.sample_count,
                        lit: target.lit,
                        stencil_format: target.stencil_format,
                        mask_interaction: target.mask_interaction,
                    },
                )
                .map_err(ShaderError::from)
            },
            |error| {
                tracing::error!(%error, ?target, "failed to build a tilemap pipeline");
            },
        )
    }

    /// True iff the cached pipeline matches `target_format` and the sprite
    /// renderer's current group-0 layout. The lazy-init system uses this to
    /// detect a stale cache after the frame target's format changed, or after
    /// a `SpriteRenderResources` rebuild replaced the layout the tilemap draws
    /// bind against.
    pub fn matches(
        &self,
        target_format: acacia_rhi::TextureFormat,
        view_bgl: &acacia_gpu::api::BindGroupLayout,
    ) -> bool {
        self.color_format == target_format && self.view_bgl == *view_bgl
    }
}

/// `PreRender` system: if `TilemapRenderResources` is missing or stale,
/// rebuild it. Idempotent and cheap once the cache is fresh. Prefers the
/// active render feature target so the tilemap pipeline matches either the
/// swapchain in standalone 2D or `RenderTargetSettings.ldr_format` when the
/// feature is inserted before UI/composite in the LDR chain.
pub fn prepare_tilemap_render_resources_system(world: &mut acacia_ecs::world::World) {
    let Some(settings) = world.get_resource::<RenderTargetSettings>().map(|settings| *settings) else {
        return;
    };
    let target_format = tilemap_target_format(world, &settings);
    // Group 0 comes from the sprite renderer, so the tilemap pipeline cannot be
    // built before it exists. `RenderPlugin2D` registers its own PreRender
    // initialization first, after the host acquires this frame's drawable.
    let Some(view_bgl) = world
        .get_resource::<SpriteRenderResources>()
        .map(|resources| resources.view_bgl.clone())
    else {
        return;
    };

    if let Some(existing) = world.get_resource::<TilemapRenderResources>()
        && existing.matches(target_format, &view_bgl)
    {
        return;
    }

    let Some(gpu) = world.get_resource::<GpuDevice>() else {
        return;
    };
    let Some(shaders) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| Arc::clone(cache.library()))
    else {
        return;
    };
    let result = TilemapRenderResources::with_color_format(&gpu, &shaders, target_format, &view_bgl);
    drop(gpu);
    match result {
        Ok(resources) => {
            world.insert_resource(resources);
        }
        Err(error) if error.is_pipeline_not_ready() => {}
        Err(error) => tracing::error!(%error, "failed to initialize tilemap render resources"),
    }
}

fn tilemap_target_format(
    world: &acacia_ecs::world::World,
    settings: &RenderTargetSettings,
) -> acacia_rhi::TextureFormat {
    if let Some(pipeline) = world.get_resource::<AcaciaRenderer>()
        && let Some(feature) = pipeline
            .feature_info()
            .into_iter()
            .find(|feature| feature.id == SPRITES_FEATURE_ID)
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

fn create_default_normal_resources(
    gpu: &GpuDevice,
    normal_bgl: &acacia_gpu::api::BindGroupLayout,
    sampler: &acacia_gpu::api::Sampler,
) -> Result<(acacia_gpu::api::Texture, Arc<acacia_gpu::api::BindGroup>), GpuError> {
    let extent = Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let texture = gpu.create_texture(
        &TextureDescriptor::new(
            extent,
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        )
        .with_label("acacia.tilemap.default_normal"),
    )?;
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &[128u8, 128, 255, 255],
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        extent,
    )?;
    let view = texture.create_view(&TextureViewDescriptor::default());
    let bind_group = Arc::new(gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        label: Some("acacia.tilemap.default_normal_bg"),
        layout: normal_bgl,
        lifetime: acacia_rhi::BindGroupLifetime::Persistent,
        entries: &[
            acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: acacia_gpu::api::BindingResource::TextureView(&view),
            },
            acacia_gpu::api::BindGroupEntry {
                binding: 1,
                resource: acacia_gpu::api::BindingResource::Sampler(sampler),
            },
        ],
    })?);
    Ok((texture, bind_group))
}

pub(crate) fn register_lazy_init_system(app: &mut App) {
    // Window hosts acquire FrameTarget after simulation; preparing during
    // update would cache the HDR fallback instead of the drawable's format.
    app.add_exclusive_system(Phase::PreRender, prepare_tilemap_render_resources_system);
}

#[cfg(test)]
#[path = "tests/render_resources/mod.rs"]
mod tests;
