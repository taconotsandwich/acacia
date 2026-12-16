//! `TilemapRenderResources` — cached GPU pipeline + bind group layout for
//! the tilemap renderer, plus a shared sampler for atlas binding.
//!
//! Bootstrapped lazily by `prepare_tilemap_render_resources_system` during
//! `PreRender`, after `acacia-render2d::SpriteRenderResources` — the tilemap
//! pipeline's group 0 is that resource's layout, because tilemap draws bind the
//! sprite renderer's `SpriteViewBuffer` there. Re-creates the pipeline if the
//! target color format changes (e.g. swapchain reconfigure), or if the sprite
//! renderer replaced that layout.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use acacia_app::App;
use acacia_ecs::{Phase, Resource};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::target_settings::RenderTargetSettings;
use acacia_render::{AcaciaRenderPipeline, FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, PipelineSlot};
use acacia_render2d::{
    RenderPassTarget2D, SPRITES_FEATURE_ID, SpriteRenderResources, SpriteTargetSpace, atlas_bind_group_layout,
};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};

use crate::pipeline::{
    TilemapPipelineDescriptor, compile_tilemap_shader, create_tilemap_pipeline, info_tiles_bind_group_layout,
};

fn is_pipeline_not_ready(error: &ShaderError) -> bool {
    matches!(error, ShaderError::Gpu(GpuError::PipelineNotReady))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum CachedTilemapPipeline<T> {
    Pending,
    Ready(T),
    Failed,
}

fn resolve_cached_tilemap_target<K, T>(
    cache: &mut HashMap<K, CachedTilemapPipeline<T>>,
    target: K,
    build: impl FnOnce() -> Result<T, ShaderError>,
    on_error: impl FnOnce(&ShaderError),
) -> Option<T>
where
    K: Eq + std::hash::Hash,
    T: Clone,
{
    match cache.get(&target) {
        Some(CachedTilemapPipeline::Ready(pipeline)) => return Some(pipeline.clone()),
        Some(CachedTilemapPipeline::Failed) => return None,
        Some(CachedTilemapPipeline::Pending) | None => {}
    }
    match build() {
        Ok(pipeline) => {
            cache.insert(target, CachedTilemapPipeline::Ready(pipeline.clone()));
            Some(pipeline)
        }
        Err(error) if is_pipeline_not_ready(&error) => {
            cache.insert(target, CachedTilemapPipeline::Pending);
            None
        }
        Err(error) => {
            on_error(&error);
            cache.insert(target, CachedTilemapPipeline::Failed);
            None
        }
    }
}

/// GPU resources shared across all tilemap draws this frame.
pub struct TilemapRenderResources {
    pub shader: acacia_gpu::api::ShaderModule,
    pub view_bgl: acacia_gpu::api::BindGroupLayout,
    pub info_tiles_bgl: acacia_gpu::api::BindGroupLayout,
    pub atlas_bgl: acacia_gpu::api::BindGroupLayout,
    /// The pipeline for a single-sampled [`Self::color_format`] target of
    /// display colours.
    pub pipeline: acacia_gpu::api::RenderPipeline,
    /// Linear-filtering sampler bound at group 2 binding 1 of every atlas
    /// bind group. Per-tileset filter mode selection lands later.
    pub sampler: acacia_gpu::api::Sampler,
    pub color_format: acacia_rhi::TextureFormat,
    /// Pipelines for the other targets cameras render into, by colour format,
    /// sample count, the light they hold and whether the pass is lit, built
    /// on first use. Targets stay pending while background compilation is in
    /// flight and cache terminal failures separately.
    other_targets: Mutex<HashMap<RenderPassTarget2D, CachedTilemapPipeline<acacia_gpu::api::RenderPipeline>>>,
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
        let pipeline = create_tilemap_pipeline(
            gpu,
            &shader,
            &view_bgl,
            &info_tiles_bgl,
            &atlas_bgl,
            TilemapPipelineDescriptor {
                color_format,
                sample_count: 1,
                lit: false,
            },
        )?;
        let sampler =
            gpu.create_sampler(&acacia_rhi::SamplerDescriptor::default().with_label("acacia.render2d.sampler"))?;

        Ok(Self {
            shader,
            view_bgl,
            info_tiles_bgl,
            atlas_bgl,
            pipeline,
            sampler,
            color_format,
            other_targets: Mutex::new(HashMap::new()),
        })
    }

    /// The single-sampled, unlit target of display colours [`Self::pipeline`]
    /// writes.
    fn default_target(color_format: acacia_rhi::TextureFormat) -> RenderPassTarget2D {
        RenderPassTarget2D {
            color_format,
            sample_count: 1,
            space: SpriteTargetSpace::Display,
            lit: false,
        }
    }

    /// The pipeline that writes the pass `target`, or `None` while
    /// compilation is pending or after a terminal failure.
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
        match other_targets.get(&target) {
            Some(CachedTilemapPipeline::Ready(pipeline)) => return Some(pipeline.clone()),
            Some(CachedTilemapPipeline::Failed) => return None,
            Some(CachedTilemapPipeline::Pending) | None => {}
        }
        let shaders = shaders?;
        resolve_cached_tilemap_target(
            &mut other_targets,
            target,
            || {
                compile_tilemap_shader(gpu, shaders, target).and_then(|shader| {
                    create_tilemap_pipeline(
                        gpu,
                        &shader,
                        &self.view_bgl,
                        &self.info_tiles_bgl,
                        &self.atlas_bgl,
                        TilemapPipelineDescriptor {
                            color_format: target.color_format,
                            sample_count: target.sample_count,
                            lit: target.lit,
                        },
                    )
                    .map_err(ShaderError::from)
                })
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
        Err(error) if is_pipeline_not_ready(&error) => {}
        Err(error) => tracing::error!(%error, "failed to initialize tilemap render resources"),
    }
}

fn tilemap_target_format(
    world: &acacia_ecs::world::World,
    settings: &RenderTargetSettings,
) -> acacia_rhi::TextureFormat {
    if let Some(pipeline) = world.get_resource::<AcaciaRenderPipeline>()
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

pub(crate) fn register_lazy_init_system(app: &mut App) {
    // Window hosts acquire FrameTarget after simulation; preparing during
    // update would cache the HDR fallback instead of the drawable's format.
    app.add_exclusive_system(Phase::PreRender, prepare_tilemap_render_resources_system);
}

#[cfg(test)]
#[path = "tests/render_resources/mod.rs"]
mod tests;
