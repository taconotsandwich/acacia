//! Motion blur reconstructed from the view's unjittered motion vectors.

mod gpu;

use acacia_core::{SettingBlock, SettingSchema, SettingValue};
use acacia_render::config::FeatureSettingError;
use acacia_render::config::settings::{f32_field, setting_f32, setting_u32, u32_field};
use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::{GpuDevice, GpuError, api::ShaderArtifactPackage};
use acacia_render::RenderPassEvent;
use acacia_render::camera::{CurrentRenderCamera, CurrentRenderView};
use acacia_render::feature::{PipelineSlot, RenderingPath};
use acacia_render::motion::MOTION;
use acacia_render::reactive::REACTIVE;
use acacia_render::{
    AcaciaRenderFeature, CurrentViewHistory, RenderTargetSettings, ResourceSizing, engine::RhiRenderGraph,
};
use acacia_render3d::Camera3D;
use acacia_rhi::TextureFormat;
use glam::Vec2;

use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};
use crate::temporal_aa::{camera_position, is_perspective};
use crate::uniforms::MotionBlurParamsGpu;

const DEPTH: &str = "depth";
const TILES: &str = "motion_blur_tiles";
const NEIGHBOURS: &str = "motion_blur_neighbours";
const COLOR: &str = "motion_blur_color";

/// The renderer's motion-blur quality and appearance settings. Shutter time
/// remains an exposure input and does not change these settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionBlurConfig {
    /// Fraction of the frame's displacement covered by the blur, from 0 to 1.
    pub amount: f32,
    /// Largest blur radius, as a fraction of the view height.
    pub max_blur_radius: f32,
    /// Reconstruction taps, from 4 to 64.
    pub sample_count: u32,
}

impl Default for MotionBlurConfig {
    fn default() -> Self {
        Self {
            amount: 0.5,
            max_blur_radius: 0.05,
            sample_count: 16,
        }
    }
}

/// Blurs moving surfaces only for cameras that opt into motion blur.
/// Tile and neighbour maxima let a moving foreground reach static pixels
/// around its edge; depth-aware reconstruction preserves occlusion.
pub struct AcaciaMotionBlurFeature {
    config: MotionBlurConfig,
    pipelines: [Arc<PostPipelineCell<gpu::Pipeline>>; 3],
}

impl AcaciaMotionBlurFeature {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_config(config: MotionBlurConfig) -> Self {
        Self {
            config,
            pipelines: std::array::from_fn(|_| PostPipelineCell::new()),
        }
    }

    pub fn config(&self) -> MotionBlurConfig {
        self.config
    }
}

impl Default for AcaciaMotionBlurFeature {
    fn default() -> Self {
        Self::with_config(MotionBlurConfig::default())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    Tile,
    Neighbour,
    Reconstruct,
}

const PASSES: [Pass; 3] = [Pass::Tile, Pass::Neighbour, Pass::Reconstruct];

impl Pass {
    fn target_format(self, hdr_format: TextureFormat) -> TextureFormat {
        match self {
            Self::Tile | Self::Neighbour => TextureFormat::Rg16Float,
            Self::Reconstruct => hdr_format,
        }
    }

    fn output(self) -> &'static str {
        match self {
            Self::Tile => TILES,
            Self::Neighbour => NEIGHBOURS,
            Self::Reconstruct => COLOR,
        }
    }

    fn entry(self) -> &'static str {
        match self {
            Self::Tile => "fs_tile",
            Self::Neighbour => "fs_neighbour",
            Self::Reconstruct => "fs_reconstruct",
        }
    }
}

pub(crate) fn current_params(
    world: &World,
    graph: &RhiRenderGraph,
    config: MotionBlurConfig,
) -> Option<MotionBlurParamsGpu> {
    let camera = world.get_resource::<CurrentRenderCamera>()?.entity?;
    let camera = world.get_component::<Camera3D>(camera)?;
    let config = config_in_view(world, config)?;
    let history = world.get_resource::<CurrentViewHistory>()?;
    let view = world.get_resource::<CurrentRenderView>()?;
    let convergence = history.state().get_or_default::<acacia_render::RenderConvergence>();
    if convergence.stable_frames() == 0 {
        convergence.request_frames(1);
    }
    if !history.is_valid() {
        return None;
    }
    let view_size = Vec2::new(
        graph.viewport_width().max(1) as f32,
        graph.viewport_height().max(1) as f32,
    );
    let max_radius = config.max_blur_radius.clamp(0.0, 0.1);
    Some(MotionBlurParamsGpu {
        inv_view_proj: view.view_projection.inverse(),
        unjittered_view_proj: view.unjittered_view_projection,
        prev_view_proj: view.previous_view_projection,
        camera_position: camera_position(view.unjittered_view_projection),
        perspective: u32::from(is_perspective(view.unjittered_view_projection)),
        view_size,
        jitter_uv: Vec2::new(view.jitter.x, -view.jitter.y) * 0.5,
        amount: config.amount.clamp(0.0, 1.0),
        max_radius,
        sample_count: config.sample_count.clamp(4, 64),
        has_motion: u32::from(graph.has_resource(MOTION)),
        has_reactive: u32::from(graph.has_resource(REACTIVE)),
        tile_size: (max_radius * view_size.y).ceil().max(1.0) as u32,
        near: camera.lens().near_clip,
        far: camera.lens().far_clip,
    })
}

fn config_in_view(world: &World, config: MotionBlurConfig) -> Option<MotionBlurConfig> {
    if !crate::camera_effect_availability::available_in_view(world) {
        return None;
    }
    let overrides = acacia_render::engine::current_camera_render_overrides(world);
    let camera_enabled = overrides
        .as_ref()
        .and_then(|o| o.feature_enabled("acacia::motion_blur"))
        .unwrap_or(false);
    let mut base = config;
    if let Some(overrides) = overrides.as_ref() {
        if let Some(SettingValue::Float(amount)) = overrides.feature_setting("acacia::motion_blur", "amount")
            && amount.is_finite()
            && (0.0..=1.0).contains(amount)
        {
            base.amount = *amount;
        }
        if let Some(SettingValue::Float(radius)) = overrides.feature_setting("acacia::motion_blur", "max_blur_radius")
            && radius.is_finite()
            && (0.0..=0.1).contains(radius)
        {
            base.max_blur_radius = *radius;
        }
        if let Some(SettingValue::UInt(samples)) = overrides.feature_setting("acacia::motion_blur", "sample_count")
            && (4..=64).contains(samples)
        {
            base.sample_count = *samples;
        }
    }
    crate::zone::in_view(world, crate::MotionBlurOverride::from_base(camera_enabled, base)).applied_to(base)
}

fn hdr_format(world: &World) -> TextureFormat {
    world
        .get_resource::<RenderTargetSettings>()
        .map_or(TextureFormat::Rgba16Float, |settings| settings.hdr_format)
}

fn motion_pipeline(
    cell: &PostPipelineCell<gpu::Pipeline>,
    gpu: &GpuDevice,
    package: &ShaderArtifactPackage,
    kind: Pass,
    target_format: TextureFormat,
    sample_count: u32,
) -> Result<Arc<gpu::Pipeline>, GpuError> {
    let key = PostPipelineKey {
        device: gpu.id(),
        supports_f16: gpu.supports_f16(),
        target_format,
        sample_count,
    };
    cell.get_or_try_build(key, || gpu::Pipeline::build(gpu, package, kind, key))
}

impl AcaciaRenderFeature for AcaciaMotionBlurFeature {
    fn id(&self) -> &'static str {
        "acacia::motion_blur"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::PostProcessing)
    }

    fn order(&self) -> i32 {
        100
    }
    fn name(&self) -> &str {
        "Motion Blur"
    }
    fn description(&self) -> &str {
        "Reconstructs motion blur from camera and object movement"
    }
    fn reads_motion(&self) -> bool {
        true
    }
    fn in_capture(&self) -> bool {
        false
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            if !graph.has_resource(graph.scene_color()) || !graph.has_resource(DEPTH) {
                return;
            }
            let Some(params) = current_params(world, graph, self.config) else {
                return;
            };
            let package = crate::shader_package::fixed(world, "motion_blur").map(Arc::new);
            let hdr_format = hdr_format(world);
            for (kind, cell) in PASSES.into_iter().zip(&self.pipelines) {
                add_pass(graph, kind, params, hdr_format, Arc::clone(cell), package.clone());
            }
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaMotionBlurFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth(DEPTH.into())]
    }

    fn warm(&self, world: &World, _path: RenderingPath) -> Result<(), acacia_render::PipelineWarmupError> {
        let Some(camera) = world
            .get_resource::<CurrentRenderCamera>()
            .and_then(|camera| camera.entity)
        else {
            return Ok(());
        };
        let Some(_camera) = world.get_component::<Camera3D>(camera) else {
            return Ok(());
        };
        if config_in_view(world, self.config).is_none() {
            return Ok(());
        }
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return Ok(());
        };
        let package = crate::shader_package::fixed(world, "motion_blur").ok_or(
            acacia_render::PipelineWarmupError::MissingResource("motion blur: baked shader package is missing"),
        )?;
        let hdr_format = hdr_format(world);
        for (kind, cell) in PASSES.into_iter().zip(&self.pipelines) {
            motion_pipeline(cell, &gpu, &package, kind, kind.target_format(hdr_format), 1)?;
        }
        Ok(())
    }

    fn draws_in_output(&self, world: &World) -> bool {
        crate::camera_effect_availability::available_in_view(world)
    }

    fn settings_schema(&self) -> SettingSchema {
        SettingSchema::new(
            self.id().to_owned(),
            vec![
                f32_field("amount", 0.5, Some(0.0), Some(1.0)),
                f32_field("max_blur_radius", 0.05, Some(0.0), Some(0.1)),
                u32_field("sample_count", 16, 4, Some(64)),
            ],
        )
        .expect("motion blur settings schema")
    }

    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        self.config = MotionBlurConfig {
            amount: setting_f32(settings, "amount")?,
            max_blur_radius: setting_f32(settings, "max_blur_radius")?,
            sample_count: setting_u32(settings, "sample_count")?,
        };
        Ok(())
    }

    fn handles_camera_override_disable(&self) -> bool {
        true
    }

    fn handles_camera_override_settings(&self) -> bool {
        true
    }
}

fn add_pass(
    graph: &mut RhiRenderGraph,
    kind: Pass,
    params: MotionBlurParamsGpu,
    hdr_format: TextureFormat,
    cache: Arc<PostPipelineCell<gpu::Pipeline>>,
    package: Option<Arc<ShaderArtifactPackage>>,
) {
    let target_format = kind.target_format(hdr_format);
    let tiles = (
        graph.viewport_width().div_ceil(params.tile_size),
        graph.viewport_height().div_ceil(params.tile_size),
    );
    graph.add_pass(kind.output(), move |builder| {
        let scene = builder.read_scene_color();
        let (depth, motion, reactive) = if kind != Pass::Neighbour {
            (
                Some(builder.read(DEPTH)),
                (params.has_motion != 0).then(|| builder.read(MOTION)),
                (params.has_reactive != 0).then(|| builder.read(REACTIVE)),
            )
        } else {
            (None, None, None)
        };
        let (velocity, target_id) = match kind {
            Pass::Tile => (
                None,
                builder.write_color_sized(
                    TILES,
                    target_format,
                    ResourceSizing::Fixed {
                        width: tiles.0,
                        height: tiles.1,
                    },
                ),
            ),
            Pass::Neighbour => (
                Some(builder.read(TILES)),
                builder.write_color_matching(NEIGHBOURS, target_format, TILES),
            ),
            Pass::Reconstruct => {
                let vel = builder.read(NEIGHBOURS);
                let out = builder.write_color_sized(
                    COLOR,
                    target_format,
                    ResourceSizing::Matching {
                        resource: scene,
                        scale: 1.0,
                    },
                );
                builder.publish_scene_color(COLOR);
                (Some(vel), out)
            }
        };
        let inputs = gpu::BindInputs {
            scene,
            depth,
            motion,
            reactive,
            velocity,
        };
        builder.set_execute(move |context, resources| {
            let Some(package) = package.as_deref() else {
                tracing::warn!("motion blur: baked shader package is missing");
                return;
            };
            let Some(target) = resources.allocations.attachment_handle(target_id) else {
                return;
            };
            let (Ok(target_format), Ok(sample_count)) = (
                resources.textures.format(target),
                resources.textures.sample_count(target),
            ) else {
                return;
            };
            let Ok(pipeline) = motion_pipeline(&cache, resources.gpu, package, kind, target_format, sample_count)
            else {
                return;
            };
            let Some(group) = gpu::bind_group(resources, &pipeline.layout, kind, inputs, &params) else {
                return;
            };
            let pass = context.pass();
            pass.set_pipeline(&pipeline.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        });
    });
}

#[cfg(test)]
#[path = "tests/motion_blur/mod.rs"]
mod tests;
