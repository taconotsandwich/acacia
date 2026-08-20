//! `TilemapRenderResources` — cached GPU pipeline + bind group layout for
//! the tilemap renderer, plus a shared sampler for atlas binding.
//!
//! Bootstrapped lazily by `prepare_tilemap_render_resources_system` during
//! `EarlyUpdate`, after `acacia-render2d::SpriteRenderResources` — the tilemap
//! pipeline's group 0 is that resource's layout, because tilemap draws bind the
//! sprite renderer's `SpriteViewBuffer` there. Re-creates the pipeline if the
//! target color format or sample count changes (e.g. MSAA toggle, swapchain
//! reconfigure), or if the sprite renderer replaced that layout.

use std::sync::Arc;

use acacia_app::App;
use acacia_ecs::{Phase, Resource};
use acacia_gpu::GpuDevice;
use acacia_render::target_settings::RenderTargetSettings;
use acacia_render::{FrameTarget, PipelineSlot, RenderPipeline, FRAME_TARGET_GRAPH_OUTPUT};
use acacia_render2d::{atlas_bind_group_layout, SpriteRenderResources, RENDER2D_FEATURE_ID};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};

use crate::pipeline::{
    compile_tilemap_shader, create_tilemap_pipeline, info_tiles_bind_group_layout,
    TilemapPipelineDescriptor,
};

/// GPU resources shared across all tilemap draws this frame.
pub struct TilemapRenderResources {
    pub shader: acacia_gpu::api::ShaderModule,
    pub view_bgl: acacia_gpu::api::BindGroupLayout,
    pub info_tiles_bgl: acacia_gpu::api::BindGroupLayout,
    pub atlas_bgl: acacia_gpu::api::BindGroupLayout,
    pub pipeline: acacia_gpu::api::RenderPipeline,
    /// Linear-filtering sampler bound at group 2 binding 1 of every atlas
    /// bind group. Per-tileset filter mode selection lands later.
    pub sampler: acacia_gpu::api::Sampler,
    pub color_format: acacia_gpu::api::TextureFormat,
    pub sample_count: u32,
}

impl Resource for TilemapRenderResources {}

impl TilemapRenderResources {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        settings: &RenderTargetSettings,
        view_bgl: &acacia_gpu::api::BindGroupLayout,
    ) -> Result<Self, ShaderError> {
        Self::with_color_format(gpu, shaders, settings, settings.hdr_format, view_bgl)
    }

    /// `view_bgl` is the sprite renderer's group-0 layout, not a fresh one:
    /// `submit_tilemap_draw` binds `SpriteViewBuffer`'s bind group at group 0,
    /// and a bind group is only valid for the layout object it was created
    /// from. A structurally identical layout is a different object and every
    /// tilemap draw is rejected.
    pub fn with_color_format(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        settings: &RenderTargetSettings,
        color_format: acacia_gpu::api::TextureFormat,
        view_bgl: &acacia_gpu::api::BindGroupLayout,
    ) -> Result<Self, ShaderError> {
        let shader = compile_tilemap_shader(gpu, shaders, color_format)?;
        let view_bgl = view_bgl.clone();
        let info_tiles_bgl = info_tiles_bind_group_layout(gpu)?;
        let atlas_bgl = atlas_bind_group_layout(gpu)?;
        let sample_count = settings.sample_count();
        let pipeline = create_tilemap_pipeline(
            gpu,
            &shader,
            &view_bgl,
            &info_tiles_bgl,
            &atlas_bgl,
            TilemapPipelineDescriptor {
                color_format,
                sample_count,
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
            sample_count,
        })
    }

    /// True iff the cached pipeline matches `target_format`, the sample count
    /// derived from `settings`, and the sprite renderer's current group-0
    /// layout. The lazy-init system uses this to detect a stale cache after a
    /// runtime `RenderTargetSettings` change, or after a
    /// `SpriteRenderResources` rebuild replaced the layout the tilemap draws
    /// bind against.
    pub fn matches(
        &self,
        target_format: acacia_gpu::api::TextureFormat,
        settings: &RenderTargetSettings,
        view_bgl: &acacia_gpu::api::BindGroupLayout,
    ) -> bool {
        self.color_format == target_format
            && self.sample_count == settings.sample_count()
            && self.view_bgl == *view_bgl
    }
}

/// `EarlyUpdate` system: if `TilemapRenderResources` is missing or stale,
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
    // built before it exists. `RenderPlugin2D` registers its own lazy init
    // first, so this is at most a one-frame wait on startup.
    let Some(view_bgl) = world
        .get_resource::<SpriteRenderResources>()
        .map(|resources| resources.view_bgl.clone())
    else {
        return;
    };

    if let Some(existing) = world.get_resource::<TilemapRenderResources>() {
        if existing.matches(target_format, &settings, &view_bgl) {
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
    let result = TilemapRenderResources::with_color_format(
        &gpu,
        &shaders,
        &settings,
        target_format,
        &view_bgl,
    );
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
    app.add_exclusive_system(Phase::EarlyUpdate, prepare_tilemap_render_resources_system);
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;

    #[test]
    fn lazy_init_no_op_without_settings_or_gpu() {
        // First early-return: `RenderTargetSettings` missing.
        let mut world = World::new();
        prepare_tilemap_render_resources_system(&mut world);
        assert!(world.get_resource::<TilemapRenderResources>().is_none());
    }

    #[test]
    fn lazy_init_no_op_when_settings_present_but_gpu_missing() {
        // Second early-return: settings inserted, but no `GpuDevice` resource.
        // The system must reach the GPU check (skipping the first guard) and
        // still leave `TilemapRenderResources` unset without panicking.
        let mut world = World::new();
        world.insert_resource(RenderTargetSettings::default());
        prepare_tilemap_render_resources_system(&mut world);
        assert!(world.get_resource::<TilemapRenderResources>().is_none());
    }

    #[test]
    fn lazy_init_waits_for_the_sprite_group_zero_layout() {
        // The tilemap pipeline binds `SpriteViewBuffer` at group 0, so it has
        // to be built from the sprite renderer's own layout object. Without
        // `SpriteRenderResources` there is no such object, and building one
        // here would produce a pipeline every tilemap draw is rejected against.
        let mut world = World::new();
        world.insert_resource(RenderTargetSettings::default());
        assert!(world.get_resource::<SpriteRenderResources>().is_none());
        prepare_tilemap_render_resources_system(&mut world);
        assert!(world.get_resource::<TilemapRenderResources>().is_none());
    }
}
