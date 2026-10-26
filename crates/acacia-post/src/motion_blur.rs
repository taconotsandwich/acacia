//! Motion blur reconstructed from the view's unjittered motion vectors.

mod gpu;

use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::{ShaderArtifactPackage, TextureFormat};
use acacia_render::camera::{CurrentRenderCamera, CurrentRenderView};
use acacia_render::feature::PipelineSlot;
use acacia_render::motion::MOTION;
use acacia_render::reactive::REACTIVE;
use acacia_render::{
    CurrentViewHistory, RenderFeature, RenderGraph, RenderTargetSettings, ResourceSizing,
};
use acacia_render3d::{Camera3D, CameraEffects};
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
pub struct MotionBlurFeature {
    config: MotionBlurConfig,
    pipelines: [Arc<PostPipelineCell<gpu::Pipeline>>; 3],
}

impl MotionBlurFeature {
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

impl Default for MotionBlurFeature {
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

impl Pass {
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
    graph: &RenderGraph,
    config: MotionBlurConfig,
) -> Option<MotionBlurParamsGpu> {
    let camera = world.get_resource::<CurrentRenderCamera>()?.entity?;
    if !crate::camera_effect_availability::available_in_view(world) {
        return None;
    }
    let camera = world.get_component::<Camera3D>(camera)?;
    let config = crate::zone::in_view(
        world,
        crate::MotionBlurOverride::inherit(
            camera.effects.contains(CameraEffects::MOTION_BLUR),
            config,
        ),
    )
    .applied_to(config)?;
    let history = world.get_resource::<CurrentViewHistory>()?;
    let view = world.get_resource::<CurrentRenderView>()?;
    let convergence = history
        .state()
        .get_or_default::<acacia_render::RenderConvergence>();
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
        near: camera.near(),
        far: camera.far(),
    })
}

impl RenderFeature for MotionBlurFeature {
    fn draws_in_output(&self, world: &World) -> bool {
        crate::camera_effect_availability::available_in_view(world)
    }

    fn id(&self) -> &'static str {
        "acacia::motion_blur"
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
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Depth(DEPTH.into()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        if !graph.has_resource(graph.scene_color()) || !graph.has_resource(DEPTH) {
            return;
        }
        let Some(params) = current_params(world, graph, self.config) else {
            return;
        };
        let package = crate::shader_package::fixed(world, "motion_blur").map(Arc::new);
        let hdr_format = world
            .get_resource::<RenderTargetSettings>()
            .map_or(TextureFormat::Rgba16Float, |settings| settings.hdr_format);
        for (index, kind) in [Pass::Tile, Pass::Neighbour, Pass::Reconstruct]
            .into_iter()
            .enumerate()
        {
            add_pass(
                graph,
                kind,
                params,
                hdr_format,
                Arc::clone(&self.pipelines[index]),
                package.clone(),
            );
        }
    }
}

fn add_pass(
    graph: &mut RenderGraph,
    kind: Pass,
    params: MotionBlurParamsGpu,
    hdr_format: TextureFormat,
    cache: Arc<PostPipelineCell<gpu::Pipeline>>,
    package: Option<Arc<ShaderArtifactPackage>>,
) {
    let tiles = (
        graph.viewport_width().div_ceil(params.tile_size),
        graph.viewport_height().div_ceil(params.tile_size),
    );
    graph.add_pass(kind.output(), move |builder| {
        let scene = builder.read_scene_color();
        if kind != Pass::Neighbour {
            builder.read(DEPTH);
            if params.has_motion != 0 {
                builder.read(MOTION);
            }
            if params.has_reactive != 0 {
                builder.read(REACTIVE);
            }
        }
        match kind {
            Pass::Tile => {
                builder.write_color_sized(
                    TILES,
                    TextureFormat::Rg16Float,
                    ResourceSizing::Fixed {
                        width: tiles.0,
                        height: tiles.1,
                    },
                );
            }
            Pass::Neighbour => {
                builder.read(TILES);
                builder.write_color_matching(NEIGHBOURS, TextureFormat::Rg16Float, TILES);
            }
            Pass::Reconstruct => {
                builder.read(NEIGHBOURS);
                builder.write_color_matching(COLOR, hdr_format, &scene);
                builder.publish_scene_color(COLOR);
            }
        }
        builder.set_execute(move |context, resources| {
            let Some(package) = package.as_deref() else {
                tracing::warn!("motion blur: baked shader package is missing");
                return;
            };
            let Some(target) = resources
                .resource_names
                .get(kind.output())
                .and_then(|&id| resources.allocations.attachment_handle(id))
            else {
                return;
            };
            let (Ok(target_format), Ok(sample_count)) = (
                resources.textures.format(target),
                resources.textures.sample_count(target),
            ) else {
                return;
            };
            let key = PostPipelineKey {
                supports_f16: resources.gpu.supports_f16(),
                target_format,
                sample_count,
            };
            let Ok(pipeline) = cache.get_or_try_build(key, || {
                gpu::Pipeline::build(resources.gpu, package, kind, key)
            }) else {
                return;
            };
            let Some(group) = gpu::bind_group(resources, &pipeline.layout, kind, &scene, &params)
            else {
                return;
            };
            let pass = context.pass();
            pass.set_pipeline(&pipeline.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        });
    });
}
