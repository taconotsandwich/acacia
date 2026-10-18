use acacia_core::{AssetId, Entity};
use acacia_ecs::{Resource, World};
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuDevice, PipelineCache, RenderTexture,
    RenderTextureRegistry, SamplerCache, TextureHandle, TexturePool, TextureStore,
};

use crate::camera::{
    scene_referred_scale, CameraClearMode, CameraViewport, CurrentRenderCamera,
    CurrentRenderCameraOutput, CurrentRenderView, RenderViewSpace,
};
use crate::camera_source::CameraSourceKind;
use crate::frame_target::FrameTarget;
use crate::graph::RenderGraph;
use crate::pipeline::{CameraRenderers, RenderPipeline};
use crate::target_settings::RenderTargetSettings;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderOutputDescriptor {
    pub camera_entity: Option<Entity>,
    pub is_main_camera: bool,
    pub viewport: CameraViewport,
    pub clear_mode: CameraClearMode,
    pub color_clear: Option<acacia_gpu::api::Color>,
    pub clear_depth: bool,
    pub draws_skybox: bool,
    /// Multiplier applied to scene-referred luminance before tone mapping.
    /// Cameras without photometric exposure use `1.0`.
    pub exposure_multiplier: f32,
    pub target_texture: Option<u64>,
    pub view: Option<CurrentRenderView>,
    /// The renderer the camera names. `None`, or a renderer with no pipeline in
    /// [`CameraRenderers`], draws with the pipeline of the camera's `kind`
    /// there, else with the live [`RenderPipeline`].
    pub renderer: Option<AssetId>,
    /// The kind of camera the output renders, `None` for an output with no
    /// camera.
    pub kind: Option<CameraSourceKind>,
    /// The layers the camera sees, all of them for an output with no camera.
    pub culling_mask: u32,
}

impl Default for RenderOutputDescriptor {
    fn default() -> Self {
        Self {
            camera_entity: None,
            is_main_camera: true,
            viewport: CameraViewport::FULL,
            clear_mode: CameraClearMode::SolidColor,
            color_clear: Some(acacia_gpu::api::Color::BLACK),
            clear_depth: true,
            draws_skybox: false,
            exposure_multiplier: 1.0,
            target_texture: None,
            view: None,
            renderer: None,
            kind: None,
            culling_mask: u32::MAX,
        }
    }
}

/// Prepares what an output draws, such as the buffers holding what its camera
/// sees, from the current [`CurrentRenderCamera`] and [`CurrentRenderView`].
/// Each output's graph is submitted before the next output is prepared, so
/// outputs can share buffers.
pub type PrepareRenderOutput = fn(&mut World);

/// The [`PrepareRenderOutput`]s run for every output, before its graph is
/// built.
#[derive(Default)]
pub struct RenderOutputPreparers {
    preparers: Vec<PrepareRenderOutput>,
}

impl RenderOutputPreparers {
    pub fn register(&mut self, prepare: PrepareRenderOutput) {
        self.preparers.push(prepare);
    }
}

impl Resource for RenderOutputPreparers {}

/// The render jobs of a camera kind that draws in the frame of another kind's
/// render system, which orders them among its own jobs by priority.
#[derive(Clone, Copy)]
pub struct InterleavedCameraJobs {
    /// The kind's cameras and their priorities, in render order.
    pub cameras: fn(&World) -> Vec<(Entity, i32)>,
    /// Render one of the cameras `cameras` returned.
    pub render: fn(&mut World, &mut RenderPipelineFrame<'_>, Entity),
}

impl Resource for InterleavedCameraJobs {}

pub struct RenderPipelineFrame<'a> {
    graph: &'a mut RenderGraph,
    frame_target: &'a FrameTarget,
    target_settings: &'a RenderTargetSettings,
    drawn_targets: Vec<Option<u64>>,
}

impl RenderPipelineFrame<'_> {
    /// Whether an output of this frame drew into `target`, a render texture or
    /// the frame target when `None`.
    pub fn has_drawn(&self, target: Option<u64>) -> bool {
        self.drawn_targets.contains(&target)
    }

    pub fn render_output(&mut self, world: &mut World, output: RenderOutputDescriptor) {
        let Some((output_texture, output_width, output_height)) =
            resolve_output_target(world, self.frame_target, output.target_texture)
        else {
            return;
        };
        if !self.has_drawn(output.target_texture) {
            self.drawn_targets.push(output.target_texture);
        }

        world.insert_resource(CurrentRenderCamera {
            entity: output.camera_entity,
            is_main: output.is_main_camera,
            target_texture: output.target_texture,
            kind: output.kind,
            culling_mask: output.culling_mask,
        });
        match output.view {
            Some(view) => world.insert_resource(view),
            None => {
                if world
                    .get_resource::<CurrentRenderView>()
                    .is_some_and(|view| view.space == RenderViewSpace::World3D)
                {
                    world.remove_resource::<CurrentRenderView>();
                }
            }
        }

        self.graph.clear();
        let viewport = output
            .viewport
            .pixel_rect(output_width.max(1), output_height.max(1));
        configure_graph_extents(self.graph, viewport, self.target_settings);
        self.graph
            .set_sample_count(self.target_settings.sample_count());
        let color_clear = if viewport_covers_target(viewport, output_width, output_height) {
            output.color_clear
        } else {
            None
        };
        if let Some(color) = color_clear {
            self.graph
                .set_clear_color(scene_referred_clear(color, output.exposure_multiplier));
        } else {
            self.graph.set_color_load();
        }
        self.graph.set_depth_clear(output.clear_depth);
        self.graph
            .import_texture(self.frame_target.output_resource(), output_texture);
        world.insert_resource(CurrentRenderCameraOutput {
            clear_mode: output.clear_mode,
            clears_color: color_clear.is_some(),
            clears_depth: output.clear_depth,
            draws_skybox: output.draws_skybox,
            exposure_multiplier: output.exposure_multiplier,
        });

        let multiview_view_count = world
            .get_resource::<GpuDevice>()
            .filter(|gpu| gpu.supports_multiview())
            .map(|gpu| gpu.max_multiview_view_count())
            .unwrap_or(0);
        world.insert_resource(crate::MultiviewSupport(multiview_view_count));

        let preparers = world
            .get_resource::<RenderOutputPreparers>()
            .map(|preparers| preparers.preparers.clone())
            .unwrap_or_default();
        for prepare in preparers {
            prepare(world);
        }

        let renderers = world.get_resource::<CameraRenderers>();
        let pipeline = renderers.as_deref().and_then(|renderers| {
            output
                .renderer
                .and_then(|renderer| renderers.pipeline(renderer))
                .or_else(|| output.kind.and_then(|kind| renderers.kind_pipeline(kind)))
        });
        match pipeline {
            Some(pipeline) => pipeline.build_graph(self.graph, world),
            None => world
                .resource::<RenderPipeline>()
                .build_graph(self.graph, world),
        }
        drop(renderers);
        self.graph.set_output(self.frame_target.output_resource());
        execute_graph(self.graph, world);
    }

    /// Draw the live pipeline's features that draw over the frame into the
    /// frame target, over what every output drew there.
    fn render_frame_overlay(&self, world: &mut World, graph: &mut RenderGraph) {
        let (width, height) = (
            self.frame_target.width.max(1),
            self.frame_target.height.max(1),
        );
        graph.clear();
        graph.set_native_output_rect(0, 0, width, height);
        graph.set_viewport_rect(0, 0, width, height);
        if self.has_drawn(None) {
            graph.set_color_load();
        } else {
            graph.set_clear_color(acacia_gpu::api::Color::BLACK);
        }
        graph.import_texture(
            self.frame_target.output_resource(),
            self.frame_target.texture,
        );
        world
            .resource::<RenderPipeline>()
            .build_frame_overlay(graph, world);
        if graph.pass_count() == 0 {
            return;
        }
        graph.set_output(self.frame_target.output_resource());
        execute_graph(graph, world);
    }
}

/// The graph the features that draw over the frame are built into, apart from
/// the outputs' graph so each keeps its own compiled shape between frames.
struct FrameOverlayGraph(RenderGraph);

impl Resource for FrameOverlayGraph {}

fn configure_graph_extents(
    graph: &mut RenderGraph,
    viewport: crate::camera::CameraViewportPixels,
    target_settings: &RenderTargetSettings,
) {
    graph.set_native_output_rect(viewport.x, viewport.y, viewport.width, viewport.height);
    let (render_width, render_height) =
        target_settings.scaled_extent(viewport.width, viewport.height);
    graph.set_viewport_rect(viewport.x, viewport.y, render_width, render_height);
}

pub fn drive_render_pipeline(
    world: &mut World,
    render: impl FnOnce(&mut World, &mut RenderPipelineFrame<'_>),
) {
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<RenderGraph>().is_none()
        || world.get_resource::<RenderPipeline>().is_none()
    {
        return;
    }
    let Some(frame_target) = world
        .get_resource::<FrameTarget>()
        .map(|target| target.clone())
    else {
        return;
    };
    let target_settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();

    if let Err(errors) = world
        .resource::<RenderPipeline>()
        .validate_for_output(frame_target.output_resource())
    {
        for error in errors {
            tracing::error!("render pipeline validation failed: {error}");
        }
        return;
    }

    let mut graph = world.remove_resource::<RenderGraph>().unwrap();
    let mut overlay = world
        .remove_resource::<FrameOverlayGraph>()
        .unwrap_or_else(|| FrameOverlayGraph(RenderGraph::new(1, 1)));
    {
        let mut frame = RenderPipelineFrame {
            graph: &mut graph,
            frame_target: &frame_target,
            target_settings: &target_settings,
            drawn_targets: Vec::new(),
        };
        render(world, &mut frame);
        frame.render_frame_overlay(world, &mut overlay.0);
    }
    world.insert_resource(overlay);
    world.insert_resource(graph);
}

pub fn render_pipeline_system(world: &mut World) {
    drive_render_pipeline(world, |world, frame| {
        frame.render_output(world, RenderOutputDescriptor::default());
    });
}

pub fn viewport_covers_target(
    viewport: crate::camera::CameraViewportPixels,
    target_width: u32,
    target_height: u32,
) -> bool {
    viewport.x == 0
        && viewport.y == 0
        && viewport.width == target_width.max(1)
        && viewport.height == target_height.max(1)
}

fn scene_referred_clear(
    mut color: acacia_gpu::api::Color,
    exposure_multiplier: f32,
) -> acacia_gpu::api::Color {
    let scale = f64::from(scene_referred_scale(exposure_multiplier));
    color.r *= scale;
    color.g *= scale;
    color.b *= scale;
    color
}

fn resolve_output_target(
    world: &mut World,
    frame_target: &FrameTarget,
    target_texture: Option<u64>,
) -> Option<(TextureHandle, u32, u32)> {
    let Some(handle_bits) = target_texture else {
        return Some((
            frame_target.texture,
            frame_target.width,
            frame_target.height,
        ));
    };

    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<RenderTextureRegistry>().is_none()
    {
        tracing::error!(
            "camera render target requires GpuDevice, TextureStore, and RenderTextureRegistry"
        );
        return None;
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut render_textures = world.remove_resource::<RenderTextureRegistry>().unwrap();
    let handle: acacia_gpu::Handle<RenderTexture> =
        unsafe { acacia_gpu::Handle::from_bits(handle_bits) };
    let target = render_textures.ensure_gpu_target(handle, &gpu, &mut textures);
    if target.is_none() {
        tracing::error!("camera render target handle {handle_bits} is invalid");
    }
    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(render_textures);
    target.map(|target| (target.color_texture, target.width, target.height))
}

fn execute_graph(graph: &mut RenderGraph, world: &mut World) {
    if world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<BufferPool>().is_none()
        || world.get_resource::<TexturePool>().is_none()
    {
        return;
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut pool = world.remove_resource::<TexturePool>().unwrap();
    let mut buffer_pool = world.remove_resource::<BufferPool>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let pipelines = world.remove_resource::<PipelineCache>().unwrap_or_default();
    let bind_groups = world
        .remove_resource::<BindGroupStore>()
        .unwrap_or_default();
    let samplers = world.remove_resource::<SamplerCache>().unwrap_or_default();

    #[cfg(feature = "profiler-gpu")]
    let result = {
        let frame_number = acacia_app::profiler_frame_number(world);
        let config = world.get_resource::<acacia_app::ProfilerConfigRes>();
        let configured = config.as_ref().is_some_and(|config| {
            config.0.enabled && config.0.gpu_profiling && frame_number.is_some()
        });
        let enabled = config.is_none() || configured;
        drop(config);
        crate::gpu_profiler::prepare_gpu_profiler(world, &gpu, configured);
        if let Some(mut profiler) = world.remove_resource::<crate::GpuProfiler>() {
            match profiler.resolve(&gpu) {
                Ok(completed) => {
                    if let Some(pending) =
                        world.get_resource_mut::<acacia_app::PendingGpuPassTimings>()
                    {
                        pending.0.extend(completed);
                    }
                }
                Err(error) => tracing::warn!("GPU profiling disabled: {error}"),
            }
            let timestamp_frame = if enabled {
                profiler.begin_frame(frame_number)
            } else {
                None
            };
            let mut pass_names = Vec::new();
            let result = graph.execute_with_world_profiled(
                &gpu,
                &mut pool,
                &mut buffer_pool,
                &mut textures,
                &mut buffers,
                &pipelines,
                &bind_groups,
                &samplers,
                world,
                timestamp_frame,
                Some(&mut pass_names),
            );
            match &result {
                Ok(submission) => profiler.submitted(*submission, pass_names),
                Err(_) => profiler.cancel_frame(),
            }
            let result = result.map(|_| ());
            world.insert_resource(profiler);
            result
        } else {
            graph.execute_with_world(
                &gpu,
                &mut pool,
                &mut buffer_pool,
                &mut textures,
                &mut buffers,
                &pipelines,
                &bind_groups,
                &samplers,
                world,
            )
        }
    };
    #[cfg(not(feature = "profiler-gpu"))]
    let result = graph.execute_with_world(
        &gpu,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
        world,
    );

    if let Err(error) = result {
        tracing::error!("render graph execution failed: {error}");
    }

    world.insert_resource(gpu);
    world.insert_resource(pool);
    world.insert_resource(buffer_pool);
    world.insert_resource(textures);
    world.insert_resource(buffers);
    world.insert_resource(pipelines);
    world.insert_resource(bind_groups);
    world.insert_resource(samplers);
}

#[cfg(test)]
#[path = "tests/driver/mod.rs"]
mod tests;
