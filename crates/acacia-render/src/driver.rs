use std::sync::Arc;

use acacia_core::{AssetId, Entity};
use acacia_ecs::{Resource, World};
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuDevice, GpuTextureId, PipelineCache, RenderTexture,
    RenderTextureRegistry, SamplerCache, TexturePool, TextureStore,
};

mod execute;
pub(crate) use execute::graph as execute_graph;

use crate::camera::{
    CameraViewport, CurrentRenderCamera, CurrentRenderCameraOutput, CurrentRenderView, RenderViewSpace,
};
use crate::camera_source::CameraSourceKind;
use crate::frame_passes::run_frame_passes;
use crate::frame_target::FrameTarget;
use crate::graph::{ColorStart, RenderGraph};
use crate::pipeline::{AcaciaRenderPipeline, CameraRenderers, OncePerFrameCover};
use crate::target_settings::RenderTargetSettings;
use crate::view_history::{ViewKey, ViewShape, ViewTarget, begin_view_history, keep_view_history};

mod output;
mod warmup;
pub use output::RenderOutputDescriptor;
pub use warmup::warm_output_pipeline;

/// Error executing a [`RenderGraph`] through [`RenderPipelineFrame::execute_graph`].
#[derive(Debug, Clone, thiserror::Error)]
pub enum RenderGraphExecuteError {
    #[error("rendering requires TextureStore, BufferStore, BufferPool and TexturePool")]
    MissingRenderResources,
    #[error("{0}")]
    Graph(#[source] Arc<crate::RenderGraphError>),
    #[error("the GPU frame was not submitted")]
    NotSubmitted,
}

impl From<crate::RenderGraphError> for RenderGraphExecuteError {
    fn from(error: crate::RenderGraphError) -> Self {
        Self::Graph(Arc::new(error))
    }
}

fn format_pipeline_validation_errors(errors: &[crate::pipeline::PipelineValidationError]) -> String {
    errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
}

#[derive(Debug, thiserror::Error)]
enum RenderDriverError {
    #[error("rendering requires {0}")]
    MissingResource(&'static str),
    #[error("render pipeline validation failed: {}", format_pipeline_validation_errors(.0))]
    PipelineValidation(Vec<crate::pipeline::PipelineValidationError>),
    #[error("camera render target is unavailable")]
    CameraTargetUnavailable,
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
    preparers: Vec<OutputPreparer>,
}

struct OutputPreparer {
    features: &'static [&'static str],
    prepare: PrepareRenderOutput,
}

impl RenderOutputPreparers {
    /// Prepare an output only when it draws one of the consuming features.
    /// An empty feature list registers unconditional output preparation.
    pub fn register(&mut self, features: &'static [&'static str], prepare: PrepareRenderOutput) {
        self.preparers.push(OutputPreparer { features, prepare });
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
    /// The output `render` would render for one of the cameras, if any.
    pub plan: fn(&World, Entity) -> Option<PlannedOutput>,
}

impl Resource for InterleavedCameraJobs {}

/// An output a frame will render, as its render system plans it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlannedOutput {
    pub camera_entity: Option<Entity>,
    pub target_texture: Option<u64>,
    pub viewport: CameraViewport,
    pub renderer: Option<AssetId>,
    pub kind: Option<CameraSourceKind>,
    pub capture: bool,
}

impl PlannedOutput {
    /// Whether `output` renders this camera into this target.
    fn is(&self, output: &RenderOutputDescriptor) -> bool {
        self.camera_entity == output.camera_entity
            && self.target_texture == output.target_texture
            && self.kind == output.kind
            && self.capture == output.capture
    }
}

impl From<&RenderOutputDescriptor> for PlannedOutput {
    fn from(output: &RenderOutputDescriptor) -> Self {
        Self {
            camera_entity: output.camera_entity,
            target_texture: output.target_texture,
            viewport: output.viewport,
            renderer: output.renderer,
            kind: output.kind,
            capture: output.capture,
        }
    }
}

/// The outputs of a frame that draw the features that draw once per frame.
enum OncePerFrame {
    /// Every output, in a frame whose outputs were not planned.
    Every,
    /// The planned outputs.
    Planned(Vec<PlannedOutput>),
}

pub struct RenderPipelineFrame<'a> {
    graph: &'a mut RenderGraph,
    frame_target: &'a FrameTarget,
    target_settings: &'a RenderTargetSettings,
    drawn_targets: Vec<Option<u64>>,
    once_per_frame: OncePerFrame,
}

impl<'a> RenderPipelineFrame<'a> {
    /// Begin a frame into `frame_target`: run the frame passes of every
    /// pipeline, which come before any of the frame's outputs.
    pub(crate) fn begin(
        world: &mut World,
        graph: &'a mut RenderGraph,
        frame_target: &'a FrameTarget,
        target_settings: &'a RenderTargetSettings,
    ) -> Self {
        world.remove_resource::<crate::CurrentRenderZones>();
        world.remove_resource::<CurrentRenderCameraOutput>();
        run_frame_passes(world, frame_target, target_settings);
        Self {
            graph,
            frame_target,
            target_settings,
            drawn_targets: Vec::new(),
            once_per_frame: OncePerFrame::Every,
        }
    }
}

impl RenderPipelineFrame<'_> {
    /// Plan the outputs the frame will render, given in render order, so the
    /// features that draw once per frame draw over the frame target once where
    /// they can. Of the outputs into the frame target whose pipeline has such
    /// a feature, the last whose features cover the target draws them: its
    /// viewport covers the target, or they draw into the target itself. When
    /// none does, as in a split screen, each of them draws them into its own
    /// view. Unplanned, every output draws them.
    pub fn plan(&mut self, world: &World, outputs: impl IntoIterator<Item = PlannedOutput>) {
        let (width, height) = (self.frame_target.width, self.frame_target.height);
        let candidates: Vec<(PlannedOutput, bool)> = outputs
            .into_iter()
            .filter(|output| !output.capture && output.target_texture.is_none())
            .filter_map(|output| {
                let cover = with_output_pipeline(
                    world,
                    output.renderer,
                    output.kind,
                    AcaciaRenderPipeline::once_per_frame_cover,
                )?;
                let viewport = output.viewport.pixel_rect(width.max(1), height.max(1));
                let covers = cover == OncePerFrameCover::FrameTarget || viewport_covers_target(viewport, width, height);
                Some((output, covers))
            })
            .collect();
        let planned = match candidates.iter().rfind(|(_, covers)| *covers) {
            Some(&(output, _)) => vec![output],
            None => candidates.into_iter().map(|(output, _)| output).collect(),
        };
        self.once_per_frame = OncePerFrame::Planned(planned);
    }

    /// Whether an output of this frame drew into `target`, a render texture or
    /// the frame target when `None`.
    pub fn has_drawn(&self, target: Option<u64>) -> bool {
        self.drawn_targets.contains(&target)
    }

    /// Execute work between outputs through this frame's graph and resource pools.
    pub fn execute_graph(
        &mut self,
        world: &mut World,
        build: impl FnOnce(&mut RenderGraph, &World),
    ) -> Result<(), RenderGraphExecuteError> {
        let frame_scoped = self.graph.frame_scoped;
        self.graph.frame_scoped = true;
        self.graph.clear();
        build(self.graph, world);
        let result = execute::graph(self.graph, world).inspect_err(|error| {
            self.frame_target.record_render_failure(Box::new(error.clone()));
        });
        self.graph.frame_scoped = frame_scoped;
        result
    }

    /// Render and copy this output, returning whether both submissions succeeded.
    pub fn render_output(&mut self, world: &mut World, output: RenderOutputDescriptor) -> bool {
        let _pipelines = acacia_gpu::PipelineCache::rendering();
        if let Err(errors) = with_output_pipeline(world, output.renderer, output.kind, |pipeline| {
            pipeline.validate_for_output(self.frame_target.output_resource())
        }) {
            for error in &errors {
                tracing::error!("render pipeline validation failed: {error}");
            }
            self.frame_target
                .record_render_failure(Box::new(RenderDriverError::PipelineValidation(errors)));
            return false;
        }
        let Some((output_texture, output_width, output_height)) =
            resolve_output_target(world, self.frame_target, output.target_texture)
        else {
            self.frame_target
                .record_render_failure(Box::new(RenderDriverError::CameraTargetUnavailable));
            return false;
        };
        if !self.has_drawn(output.target_texture) {
            self.drawn_targets.push(output.target_texture);
        }

        warmup::install_output_context(world, &output);

        self.graph.clear();
        let viewport = output.viewport.pixel_rect(output_width.max(1), output_height.max(1));
        let settings = output_target_settings(self.target_settings, output.capture);
        configure_graph_extents(self.graph, viewport, &settings);
        self.graph.set_sample_count(self.target_settings.sample_count());
        // The camera clears its own view, but a viewport that leaves part of
        // the target to other cameras keeps the target's pixels, while the
        // textures the graph allocates for it still clear. A capture renders
        // all of its target. The solid clear colour is display-referred:
        // `hdr` takes it as authored, whatever the camera's exposure.
        let covers = output.capture || viewport_covers_target(viewport, output_width, output_height);
        self.graph.color_start = match output.color_clear {
            Some(color) if covers => ColorStart::Clear(color),
            Some(color) => ColorStart::ClearAllocated(color),
            None => ColorStart::LoadImported,
        };
        self.graph.set_depth_clear(output.clear_depth);
        self.graph
            .import_texture(self.frame_target.output_resource(), output_texture);
        self.graph.set_output(self.frame_target.output_resource());
        let multiview_view_count = world
            .get_resource::<GpuDevice>()
            .filter(|gpu| gpu.supports_multiview())
            .map(|gpu| gpu.max_multiview_view_count())
            .unwrap_or(0);
        world.insert_resource(crate::MultiviewSupport(multiview_view_count));

        let view = ViewKey {
            camera: output.camera_entity,
            kind: output.kind,
            target: match output.target_texture {
                Some(texture) => ViewTarget::Texture(texture),
                None => ViewTarget::Frame(self.frame_target.kind),
            },
        };
        let (_, _, render_width, render_height) = self.graph.viewport_rect();
        // A capture is a still no later frame resolves, so it never jitters.
        let jitters = !output.capture
            && with_output_pipeline(world, output.renderer, output.kind, |pipeline| pipeline.jitters(world));
        world.resource_mut::<CurrentRenderCameraOutput>().jitters = jitters;
        begin_view_history(
            world,
            view,
            ViewShape {
                render_size: (render_width, render_height),
                output_size: (viewport.width, viewport.height),
                renderer: selected_renderer(world, output.renderer, output.kind),
            },
            jitters,
            output.capture,
        );

        crate::zones::set_output_zones(world, output.zone_query.clone(), output.zone_anchor);
        // Whether a feature samples motion can depend on the output's zones.
        let motion_vectors = !output.capture
            && with_output_pipeline(world, output.renderer, output.kind, |pipeline| {
                pipeline.reads_motion(world)
            });
        world.resource_mut::<CurrentRenderCameraOutput>().motion_vectors = motion_vectors;

        let preparers: Vec<PrepareRenderOutput> =
            with_output_pipeline(world, output.renderer, output.kind, |pipeline| {
                world
                    .get_resource::<RenderOutputPreparers>()
                    .map(|preparers| {
                        preparers
                            .preparers
                            .iter()
                            .filter(|entry| {
                                entry.features.is_empty()
                                    || entry.features.iter().any(|id| pipeline.draws_feature(id, world))
                            })
                            .map(|entry| entry.prepare)
                            .collect()
                    })
                    .unwrap_or_default()
            });
        for prepare in preparers {
            prepare(world);
        }

        let once_per_frame = match &self.once_per_frame {
            OncePerFrame::Every => true,
            OncePerFrame::Planned(planned) => planned.iter().any(|planned| planned.is(&output)),
        };
        let graph = &mut *self.graph;
        let world_ref: &World = world;
        let pipeline = with_output_pipeline(world_ref, output.renderer, output.kind, Clone::clone);
        let mut warm_plans = Vec::new();
        pipeline.build_output_graph_observed(
            graph,
            world_ref,
            once_per_frame,
            output.capture,
            |entry, scene, passes| warm_plans.push((entry.feature.clone(), scene, passes)),
        );
        if self.graph.pass_count() == 0 {
            let target = self.frame_target.output_resource();
            let format = crate::graph_output_format(self.graph, world).unwrap_or(self.frame_target.format);
            self.graph.add_pass("clear_empty_output", |builder| {
                builder.write_color(target, format);
            });
        }
        let writes_frame = output.target_texture.is_none()
            && self
                .graph
                .resource_names
                .get(self.frame_target.output_resource())
                .is_some_and(|id| !self.graph.resources[id.0 as usize].writers.is_empty());
        let capture_source = output.capture.then(|| crate::capture::keep_capture_source(self.graph));
        if let Err(error) = pipeline.warm_built(world, self.graph, warm_plans) {
            tracing::warn!(%error, "render graph pipeline preparation failed");
        }
        let mut succeeded = true;
        match execute::graph(self.graph, world) {
            Ok(()) if writes_frame => self.frame_target.record_rendered(),
            Ok(()) => {}
            Err(error) => {
                succeeded = false;
                tracing::error!("render graph execution failed: {error}");
                self.frame_target.record_render_failure(Box::new(error));
            }
        }
        let kept = self.graph.take_kept_textures();
        let kept = if let Some(source) = capture_source {
            let (kept, result) = crate::capture::finish_capture(world, kept, output_texture, viewport, source);
            if let Err(error) = result {
                succeeded = false;
                tracing::error!("capture output failed: {error}");
                self.frame_target.record_render_failure(Box::new(error));
            }
            kept
        } else {
            kept
        };
        keep_view_history(world, view, kept, output.capture);
        succeeded
    }
}

/// Run `f` with the pipeline an output of `renderer` and `kind` draws with:
/// the renderer's in [`CameraRenderers`], else the kind's there, else the live
/// [`AcaciaRenderPipeline`].
fn selected_renderer(world: &World, renderer: Option<AssetId>, kind: Option<CameraSourceKind>) -> Option<AssetId> {
    let renderers = world.get_resource::<CameraRenderers>()?;
    let selected = match renderers.resolve(renderer, kind) {
        acacia_core::AssetReferenceResolution::Assigned(id)
        | acacia_core::AssetReferenceResolution::ProjectDefault(id) => id,
        acacia_core::AssetReferenceResolution::BuiltIn => return None,
    };
    renderers.pipeline(selected).map(|_| selected)
}

fn with_output_pipeline<R>(
    world: &World,
    renderer: Option<AssetId>,
    kind: Option<CameraSourceKind>,
    f: impl FnOnce(&AcaciaRenderPipeline) -> R,
) -> R {
    let renderers = world.get_resource::<CameraRenderers>();
    let pipeline = renderers.as_deref().and_then(|renderers| {
        let selected = selected_renderer(world, renderer, kind);
        selected
            .and_then(|renderer| renderers.pipeline(renderer))
            .or_else(|| kind.and_then(|kind| renderers.kind_pipeline(kind)))
    });
    match pipeline {
        Some(pipeline) => f(pipeline),
        None => f(&world.resource::<AcaciaRenderPipeline>()),
    }
}

fn output_target_settings(settings: &RenderTargetSettings, capture: bool) -> RenderTargetSettings {
    if capture {
        RenderTargetSettings {
            render_scale: 1.0,
            ..*settings
        }
    } else {
        *settings
    }
}

/// The extent this actual output will render, through the same target and scale
/// resolution used when its graph is configured. No view history is advanced.
pub fn output_render_extent(world: &mut World, output: &RenderOutputDescriptor) -> Option<(u32, u32)> {
    let target = world.get_resource::<FrameTarget>().map(|target| target.clone())?;
    let (_, width, height) = resolve_output_target(world, &target, output.target_texture)?;
    let viewport = output.viewport.pixel_rect(width.max(1), height.max(1));
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    Some(output_target_settings(&settings, output.capture).scaled_extent(viewport.width, viewport.height))
}

pub(crate) fn configure_graph_extents(
    graph: &mut RenderGraph,
    viewport: crate::camera::CameraViewportPixels,
    target_settings: &RenderTargetSettings,
) {
    graph.set_native_output_rect(viewport.x, viewport.y, viewport.width, viewport.height);
    let (render_width, render_height) = target_settings.scaled_extent(viewport.width, viewport.height);
    graph.set_viewport_rect(viewport.x, viewport.y, render_width, render_height);
}

pub fn drive_render_pipeline<P>(
    world: &mut World,
    prepare: impl FnOnce(&mut World) -> Result<P, Box<dyn std::error::Error + Send + Sync>>,
    render: impl FnOnce(&mut World, &mut RenderPipelineFrame<'_>, P),
) {
    let Some(frame_target) = world.get_resource::<FrameTarget>().map(|target| target.clone()) else {
        return;
    };
    for (name, missing) in [
        ("GpuDevice", world.get_resource::<GpuDevice>().is_none()),
        ("RenderGraph", world.get_resource::<RenderGraph>().is_none()),
        (
            "AcaciaRenderPipeline",
            world.get_resource::<AcaciaRenderPipeline>().is_none(),
        ),
    ] {
        if missing {
            frame_target.record_render_failure(Box::new(RenderDriverError::MissingResource(name)));
            return;
        }
    }
    let target_settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();

    render_admitted_frame(world, &frame_target, &target_settings, prepare, render);
}

/// Execute one admitted attempt. Preparation owns its data and releases every
/// world/store borrow before frame passes begin.
fn render_admitted_frame<P>(
    world: &mut World,
    frame_target: &FrameTarget,
    target_settings: &RenderTargetSettings,
    prepare: impl FnOnce(&mut World) -> Result<P, Box<dyn std::error::Error + Send + Sync>>,
    render: impl FnOnce(&mut World, &mut RenderPipelineFrame<'_>, P),
) {
    world.remove_resource::<crate::FrameRenderViews>();
    let plan = match prepare(world) {
        Ok(plan) => plan,
        Err(error) => {
            frame_target.record_render_failure(error);
            return;
        }
    };
    let mut graph = world.remove_resource::<RenderGraph>().unwrap();
    {
        let mut frame = RenderPipelineFrame::begin(world, &mut graph, frame_target, target_settings);
        render(world, &mut frame, plan);
    }
    world.insert_resource(graph);
    // After every output, so a capture copies the frame as finally composed.
    crate::screen_capture::capture_screen(world, frame_target);
}

pub fn render_pipeline_system(world: &mut World) {
    drive_render_pipeline(
        world,
        |_| Ok(()),
        |world, frame, ()| {
            frame.render_output(world, RenderOutputDescriptor::default());
        },
    );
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

fn resolve_output_target(
    world: &mut World,
    frame_target: &FrameTarget,
    target_texture: Option<u64>,
) -> Option<(GpuTextureId, u32, u32)> {
    let Some(handle_bits) = target_texture else {
        return Some((frame_target.texture, frame_target.width, frame_target.height));
    };

    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<RenderTextureRegistry>().is_none()
    {
        tracing::error!("camera render target requires GpuDevice, TextureStore, and RenderTextureRegistry");
        return None;
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut render_textures = world.remove_resource::<RenderTextureRegistry>().unwrap();
    let handle: acacia_rhi::Handle<RenderTexture> =
        acacia_rhi::Handle::from_bits(handle_bits).unwrap_or(acacia_rhi::Handle::PLACEHOLDER);
    let target = render_textures.ensure_gpu_target(handle, &gpu, &mut textures);
    if target.is_none() {
        tracing::error!("camera render target handle {handle_bits} is invalid");
    }
    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(render_textures);
    target.map(|target| (target.color_texture, target.width, target.height))
}

#[cfg(test)]
#[path = "tests/driver/mod.rs"]
mod tests;
