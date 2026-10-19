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
use acacia_gpu::GpuDevice;
use acacia_render::target_settings::RenderTargetSettings;
use acacia_render::{FrameTarget, PipelineSlot, RenderPipeline, FRAME_TARGET_GRAPH_OUTPUT};
use acacia_render2d::{
    atlas_bind_group_layout, SpriteRenderResources, SpriteTargetSpace, RENDER2D_FEATURE_ID,
};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};

use crate::pipeline::{
    compile_tilemap_shader, create_tilemap_pipeline, info_tiles_bind_group_layout,
    TilemapPipelineDescriptor,
};

/// A target's colour format, sample count and the light it holds.
type TilemapTarget = (acacia_gpu::api::TextureFormat, u32, SpriteTargetSpace);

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
    pub color_format: acacia_gpu::api::TextureFormat,
    /// Pipelines for the other targets cameras render into, by colour format,
    /// sample count and the light they hold, built on first use. A failed
    /// build is kept as `None`.
    other_targets: Mutex<HashMap<TilemapTarget, Option<acacia_gpu::api::RenderPipeline>>>,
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
        color_format: acacia_gpu::api::TextureFormat,
        view_bgl: &acacia_gpu::api::BindGroupLayout,
    ) -> Result<Self, ShaderError> {
        let shader =
            compile_tilemap_shader(gpu, shaders, color_format, SpriteTargetSpace::Display)?;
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
            },
        )?;
        let sampler = gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
            label: Some("acacia.render2d.sampler"),
            mag_filter: acacia_gpu::api::FilterMode::Nearest,
            min_filter: acacia_gpu::api::FilterMode::Nearest,
            mipmap_filter: acacia_gpu::api::MipmapFilterMode::Nearest,
            ..Default::default()
        })?;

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

    /// The pipeline that writes a `color_format` target of `sample_count`
    /// samples holding `space`'s light, or `None` when one cannot be built
    /// for that target.
    pub fn pipeline_for(
        &self,
        gpu: &GpuDevice,
        shaders: Option<&ShaderLibrary>,
        color_format: acacia_gpu::api::TextureFormat,
        sample_count: u32,
        space: SpriteTargetSpace,
    ) -> Option<acacia_gpu::api::RenderPipeline> {
        if color_format == self.color_format
            && sample_count == 1
            && space == SpriteTargetSpace::Display
        {
            return Some(self.pipeline.clone());
        }
        let mut other_targets = self
            .other_targets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let target = (color_format, sample_count, space);
        if let Some(pipeline) = other_targets.get(&target) {
            return pipeline.clone();
        }
        let pipeline = compile_tilemap_shader(gpu, shaders?, color_format, space)
            .and_then(|shader| {
                create_tilemap_pipeline(
                    gpu,
                    &shader,
                    &self.view_bgl,
                    &self.info_tiles_bgl,
                    &self.atlas_bgl,
                    TilemapPipelineDescriptor {
                        color_format,
                        sample_count,
                    },
                )
                .map_err(ShaderError::from)
            })
            .inspect_err(|error| {
                tracing::error!(
                    %error,
                    ?color_format,
                    sample_count,
                    ?space,
                    "failed to build a tilemap pipeline"
                );
            })
            .ok();
        other_targets.insert(target, pipeline.clone());
        pipeline
    }

    /// True iff the cached pipeline matches `target_format` and the sprite
    /// renderer's current group-0 layout. The lazy-init system uses this to
    /// detect a stale cache after the frame target's format changed, or after
    /// a `SpriteRenderResources` rebuild replaced the layout the tilemap draws
    /// bind against.
    pub fn matches(
        &self,
        target_format: acacia_gpu::api::TextureFormat,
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
    let Some(settings) = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
    else {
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

    if let Some(existing) = world.get_resource::<TilemapRenderResources>() {
        if existing.matches(target_format, &view_bgl) {
            return;
        }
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
    let result =
        TilemapRenderResources::with_color_format(&gpu, &shaders, target_format, &view_bgl);
    drop(gpu);
    match result {
        Ok(resources) => {
            world.insert_resource(resources);
        }
        Err(error) => tracing::error!(%error, "failed to initialize tilemap render resources"),
    }
}

fn tilemap_target_format(
    world: &acacia_ecs::world::World,
    settings: &RenderTargetSettings,
) -> acacia_gpu::api::TextureFormat {
    if let Some(pipeline) = world.get_resource::<RenderPipeline>() {
        if let Some(feature) = pipeline
            .feature_info()
            .into_iter()
            .find(|feature| feature.id == RENDER2D_FEATURE_ID)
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
            if feature.produces.iter().any(
                |slot| matches!(slot, PipelineSlot::Color(name) if name == FRAME_TARGET_GRAPH_OUTPUT),
            ) {
                return world
                    .get_resource::<FrameTarget>()
                    .map(|ft| ft.format)
                    .unwrap_or(settings.hdr_format);
            }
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
