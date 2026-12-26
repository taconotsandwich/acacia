use std::sync::Arc;

use acacia_core::{AssetId, Entity};
use acacia_ecs::{Resource, World};
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuDevice, GpuTextureId, PipelineCache, RenderTextureEntry,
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
use crate::graph::{ColorStart, RhiRenderGraph};
use crate::pipeline::{AcaciaRenderer, CameraRenderers, OncePerFrameCover};
use crate::target_settings::{RenderTargetSettings, device_max_dimension};
use crate::view_history::{ViewKey, ViewShape, ViewTarget, begin_view_history, keep_view_history};

mod cameras;
pub(crate) mod output;
mod pipeline_frame;
mod warmup;
pub(crate) use cameras::FrameCamera;
pub use cameras::{KindCameras, draws_scene};
pub(crate) use output::OutputUpscale;
pub use output::RenderOutputDescriptor;
pub use pipeline_frame::{
    AcaciaRenderPipeline, AcaciaRenderPipelineFrame, RenderPipelineCallback, RenderPipelineDiagnostics,
    RenderPipelineHost, RenderPipelineOverrideDiagnostic, RenderPipelineOverrideError, RenderPipelineOverridePolicy,
    clear_render_pipeline_host, frame_render_camera_by_address, install_render_pipeline, install_render_pipeline_host,
};
pub use warmup::warm_output_pipeline;

/// Error executing a [`RhiRenderGraph`] through [`RenderFrame::execute_graph`].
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
    #[error("camera renderers have not been assembled; call assemble_renderers before rendering")]
    RenderersNotAssembled,
}

/// Prepares what an output draws, such as the buffers holding what its camera
/// sees, from the current [`CurrentRenderCamera`] and [`CurrentRenderView`].
/// Each output's graph is submitted before the next output is prepared, so
/// outputs can share buffers.
pub type PrepareRenderOutput = fn(&mut World);

/// Prepares a frame for the outputs it will render, given in render order,
/// before its frame passes run. An error fails the frame.
pub type PrepareRenderFrame =
    fn(&mut World, &[RenderOutputDescriptor]) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;

/// Renders what a frame's camera outputs read, such as captures, after its
/// frame passes and before its first camera output.
pub type RenderBeforeCameras = fn(&mut World, &mut RenderFrame<'_>);

/// The [`PrepareRenderOutput`]s run for every output, before its graph is
/// built, and the frame steps every frame [`render_pipeline_system`] renders
/// runs, in the order they were registered.
#[derive(Default)]
pub struct RenderOutputPreparers {
    preparers: Vec<OutputPreparer>,
    frames: Vec<PrepareRenderFrame>,
    before_cameras: Vec<RenderBeforeCameras>,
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

    /// Prepare every frame once its cameras are planned, before its frame
    /// passes run.
    pub fn register_frame(&mut self, prepare: PrepareRenderFrame) {
        self.frames.push(prepare);
    }

    /// Render in every frame, once its outputs are planned and before its
    /// first camera output.
    pub fn register_before_cameras(&mut self, render: RenderBeforeCameras) {
        self.before_cameras.push(render);
    }
}

impl Resource for RenderOutputPreparers {}

/// An output a frame will render, as the frame plans it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PlannedOutput {
    camera_entity: Option<Entity>,
    target_texture: Option<u64>,
    viewport: CameraViewport,
    renderer: Option<AssetId>,
    kind: Option<CameraSourceKind>,
    capture: bool,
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

/// Engine-internal frame driver used by camera kinds, frame steps, and
/// [`drive_render_pipeline`]. Script code interacts with the narrowed
/// [`AcaciaRenderPipelineFrame`] instead.
pub struct RenderFrame<'a> {
    graph: &'a mut RhiRenderGraph,
    pub(crate) frame_target: &'a FrameTarget,
    pub(crate) target_settings: &'a RenderTargetSettings,
    drawn_targets: Vec<Option<u64>>,
    once_per_frame: OncePerFrame,
    last_output_succeeded: bool,
}

impl<'a> RenderFrame<'a> {
    /// Begin a frame into `frame_target`: run the frame passes of every
    /// pipeline, which come before any of the frame's outputs.
    pub(crate) fn begin(
        world: &mut World,
        graph: &'a mut RhiRenderGraph,
        frame_target: &'a FrameTarget,
        target_settings: &'a RenderTargetSettings,
    ) -> Self {
        world.remove_resource::<crate::CurrentRenderZones>();
        world.remove_resource::<CurrentRenderCameraOutput>();
        world.remove_resource::<crate::camera_overrides::CurrentCameraRenderOverrides>();
        #[cfg(feature = "profiler")]
        let stage = acacia_profiler::scope::ScopeGuard::new_static("render.frame_passes");
        run_frame_passes(world, frame_target, target_settings);
        #[cfg(feature = "profiler")]
        drop(stage);
        Self {
            graph,
            frame_target,
            target_settings,
            drawn_targets: Vec::new(),
            once_per_frame: OncePerFrame::Every,
            last_output_succeeded: false,
        }
    }
}

impl RenderFrame<'_> {
    pub(crate) fn clear_last_output_succeeded(&mut self) {
        self.last_output_succeeded = false;
    }

    pub(crate) fn last_output_succeeded(&self) -> bool {
        self.last_output_succeeded
    }

    pub(crate) fn reset_for_fallback(&mut self) {
        self.frame_target.begin_frame();
        self.drawn_targets.clear();
        self.once_per_frame = OncePerFrame::Every;
        self.last_output_succeeded = false;
    }

    /// Plan the outputs the frame will render, given in render order, so the
    /// features that draw once per frame draw over the frame target once where
    /// they can. Of the outputs into the frame target whose pipeline has such
    /// a feature, the last whose features cover the target draws them: its
    /// viewport covers the target, or they draw into the target itself. When
    /// none does, as in a split screen, each of them draws them into its own
    /// view. Unplanned, every output draws them.
    pub(crate) fn plan(&mut self, world: &World, outputs: impl IntoIterator<Item = PlannedOutput>) {
        let (width, height) = (self.frame_target.width, self.frame_target.height);
        let candidates: Vec<(PlannedOutput, bool)> = outputs
            .into_iter()
            .filter(|output| !output.capture && output.target_texture.is_none())
            .filter_map(|output| {
                let cover = with_output_pipeline(
                    world,
                    output.renderer,
                    output.kind,
                    AcaciaRenderer::once_per_frame_cover,
                )?;
                let viewport = crate::engine::viewport_pixel_rect(output.viewport, width.max(1), height.max(1));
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
        build: impl FnOnce(&mut RhiRenderGraph, &World),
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

    /// Construct an owned frame-scoped [`crate::RenderGraph`] with the frame
    /// target imported as the output resource, plus its context snapshot.
    pub(crate) fn begin_script_graph(
        &mut self,
        world: &World,
    ) -> (crate::RenderGraph, crate::render_graph::RenderGraphContextDesc) {
        let mut rhi = RhiRenderGraph::new(self.frame_target.width.max(1), self.frame_target.height.max(1));
        rhi.frame_scoped = true;
        let viewport = crate::camera::CameraViewportPixels {
            x: 0,
            y: 0,
            width: self.frame_target.width.max(1),
            height: self.frame_target.height.max(1),
        };
        configure_graph_extents(&mut rhi, viewport, self.target_settings, device_max_dimension(world));
        rhi.set_sample_count(self.target_settings.sample_count());
        rhi.set_color_load();
        rhi.set_depth_clear(false);
        rhi.import_texture(self.frame_target.output_resource(), self.frame_target.texture);
        rhi.set_output(self.frame_target.output_resource());
        let ctx_desc = crate::RenderGraphContext::for_frame(&rhi, world).to_desc();
        let script_graph = crate::RenderGraph::from_rhi(rhi, Some(world));
        (script_graph, ctx_desc)
    }

    /// Execute a previously built frame-scoped [`crate::RenderGraph`] natively
    /// on this frame.
    pub(crate) fn finish_script_graph(
        &mut self,
        world: &mut World,
        script_graph: crate::RenderGraph,
    ) -> Result<(), crate::RenderGraphError> {
        let saved_frame_scoped = self.graph.frame_scoped;
        *self.graph = script_graph.into_rhi();
        self.graph.frame_scoped = true;

        if self.graph.pass_count() == 0 {
            self.graph.frame_scoped = saved_frame_scoped;
            return Ok(());
        }
        let writes_frame = self
            .graph
            .resource_names
            .get(self.frame_target.output_resource())
            .is_some_and(|id| !self.graph.resources[id.0 as usize].writers.is_empty());
        let exec_result = execute::graph(self.graph, world);
        self.graph.frame_scoped = saved_frame_scoped;
        match exec_result {
            Ok(()) => {
                if writes_frame {
                    if !self.has_drawn(None) {
                        self.drawn_targets.push(None);
                    }
                    self.frame_target.record_rendered();
                }
                Ok(())
            }
            Err(error) => {
                self.frame_target.record_render_failure(Box::new(error.clone()));
                Err(crate::RenderGraphError::GpuFailure {
                    detail: error.to_string(),
                })
            }
        }
    }

    /// Build and execute script [`crate::RenderGraph`] passes natively on this
    /// frame's graph with the frame target imported as the output resource.
    pub(crate) fn execute_script_graph<F>(&mut self, world: &mut World, build: F) -> Result<(), crate::RenderGraphError>
    where
        F: FnOnce(&mut crate::RenderGraph, &crate::RenderGraphContext<'_>) -> Result<(), crate::RenderGraphError>,
    {
        let (mut script_graph, ctx_desc) = self.begin_script_graph(world);
        let build_result = {
            let ctx = crate::RenderGraphContext::standalone(ctx_desc, Some(world));
            build(&mut script_graph, &ctx)
        };
        build_result?;
        self.finish_script_graph(world, script_graph)
    }

    /// Render and copy this output, returning whether both submissions succeeded.
    pub fn render_output(&mut self, world: &mut World, output: RenderOutputDescriptor) -> bool {
        #[cfg(feature = "profiler")]
        let _scope = acacia_profiler::scope::ScopeGuard::new_static("render.output");
        #[cfg(feature = "profiler")]
        let stage = acacia_profiler::scope::ScopeGuard::new_static("render.output.setup");
        self.last_output_succeeded = false;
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
        let pipeline = resolve_output_pipeline(world, output.renderer, output.kind);
        let has_overrides = world
            .get_resource::<crate::camera_overrides::CurrentCameraRenderOverrides>()
            .is_some_and(|current| !current.0.is_empty());
        if has_overrides && let Err(errors) = pipeline.validate_for_output(self.frame_target.output_resource()) {
            for error in &errors {
                tracing::error!("render pipeline validation failed with camera overrides: {error}");
            }
            self.frame_target
                .record_render_failure(Box::new(RenderDriverError::PipelineValidation(errors)));
            return false;
        }

        self.graph.clear();
        let viewport = resolve_output_viewport_pixels(&output, output_width, output_height);
        let settings = output_target_settings(self.target_settings, output.capture);
        configure_graph_extents_for_output(
            self.graph,
            viewport,
            &settings,
            output.render_extent,
            output.capture,
            device_max_dimension(world),
        );
        if !output.capture {
            self.graph.set_output_upscale(output.upscale);
        }
        self.graph.set_sample_count(self.target_settings.sample_count());
        // The camera clears its own view, but a viewport that leaves part of
        // the target to other cameras keeps the target's pixels, while the
        // textures the graph allocates for it still clear. A capture renders
        // all of its target. The solid clear colour is display-referred:
        // `hdr` takes it as authored, whatever the camera's exposure.
        let covers =
            output.capture || output.clears_target || viewport_covers_target(viewport, output_width, output_height);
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
        let jitters = !output.capture && pipeline.jitters(world);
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
        let motion_vectors = !output.capture && pipeline.reads_motion(world);
        world.resource_mut::<CurrentRenderCameraOutput>().motion_vectors = motion_vectors;
        #[cfg(feature = "profiler")]
        drop(stage);

        #[cfg(feature = "profiler")]
        let stage = acacia_profiler::scope::ScopeGuard::new_static("render.output.prepare");
        let preparers: Vec<PrepareRenderOutput> = world
            .get_resource::<RenderOutputPreparers>()
            .map(|preparers| {
                preparers
                    .preparers
                    .iter()
                    .filter(|entry| {
                        entry.features.is_empty() || entry.features.iter().any(|id| pipeline.draws_feature(id, world))
                    })
                    .map(|entry| entry.prepare)
                    .collect()
            })
            .unwrap_or_default();
        for prepare in preparers {
            prepare(world);
        }
        #[cfg(feature = "profiler")]
        drop(stage);

        let once_per_frame = match &self.once_per_frame {
            OncePerFrame::Every => true,
            OncePerFrame::Planned(planned) => planned.iter().any(|planned| planned.is(&output)),
        };
        let script_camera = crate::script_feature::AcaciaRenderCamera::new(render_width, render_height)
            .with_entity(output.camera_entity)
            .with_kind(output.kind)
            .with_is_main(output.is_main_camera)
            .with_viewport(output.viewport)
            .with_culling_mask(output.culling_mask)
            .with_is_capture(output.capture)
            .with_clear_mode(output.clear_mode)
            .with_renderer(output.renderer);
        world.insert_resource(crate::script_feature::CurrentScriptRenderCamera(script_camera.clone()));
        crate::pipeline_events::emit_render_pipeline_event(
            world,
            &crate::pipeline_events::RenderPipelineEvent::camera_event(
                crate::pipeline_events::RenderPipelineEventKind::BeginCameraRendering,
                script_camera.clone(),
            ),
        );
        #[cfg(feature = "profiler")]
        let stage = acacia_profiler::scope::ScopeGuard::new_static("render.output.build_graph");
        let graph = &mut *self.graph;
        let world_ref: &World = world;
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
        #[cfg(feature = "profiler")]
        drop(stage);
        #[cfg(feature = "profiler")]
        let stage = acacia_profiler::scope::ScopeGuard::new_static("render.output.warm");
        if let Err(error) = pipeline.warm_built(world, self.graph, warm_plans) {
            tracing::warn!(%error, "render graph pipeline preparation failed");
        }
        #[cfg(feature = "profiler")]
        drop(stage);
        let mut succeeded = true;
        #[cfg(feature = "profiler")]
        let stage = acacia_profiler::scope::ScopeGuard::new_static("render.output.execute");
        match execute::graph(self.graph, world) {
            Ok(()) if writes_frame => self.frame_target.record_rendered(),
            Ok(()) => {}
            Err(error) => {
                succeeded = false;
                tracing::error!("render graph execution failed: {error}");
                self.frame_target.record_render_failure(Box::new(error));
            }
        }
        #[cfg(feature = "profiler")]
        drop(stage);
        #[cfg(feature = "profiler")]
        let stage = acacia_profiler::scope::ScopeGuard::new_static("render.output.finish");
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
        #[cfg(feature = "profiler")]
        drop(stage);
        crate::pipeline_events::emit_render_pipeline_event(
            world,
            &crate::pipeline_events::RenderPipelineEvent::camera_event(
                crate::pipeline_events::RenderPipelineEventKind::EndCameraRendering,
                script_camera,
            ),
        );
        self.last_output_succeeded = succeeded;
        succeeded
    }
}

/// Run `f` with the pipeline an output of `renderer` and `kind` draws with:
/// the renderer's in [`CameraRenderers`], else the kind's there, else the live
/// [`AcaciaRenderer`].
fn selected_renderer(world: &World, renderer: Option<AssetId>, kind: Option<CameraSourceKind>) -> Option<AssetId> {
    let renderers = world.get_resource::<CameraRenderers>()?;
    let selected = match renderers.resolve(renderer, kind) {
        acacia_core::AssetReferenceResolution::Assigned(id)
        | acacia_core::AssetReferenceResolution::ProjectDefault(id) => id,
        acacia_core::AssetReferenceResolution::BuiltIn => return None,
    };
    renderers.renderer(selected).map(|_| selected)
}

fn with_output_pipeline<R>(
    world: &World,
    renderer: Option<AssetId>,
    kind: Option<CameraSourceKind>,
    f: impl FnOnce(&AcaciaRenderer) -> R,
) -> R {
    let renderers = world.get_resource::<CameraRenderers>();
    let pipeline = renderers.as_deref().and_then(|renderers| {
        let selected = selected_renderer(world, renderer, kind);
        selected
            .and_then(|renderer| renderers.renderer(renderer))
            .or_else(|| kind.and_then(|kind| renderers.kind_renderer(kind)))
    });
    match pipeline {
        Some(pipeline) => f(pipeline),
        None => f(&world.resource::<AcaciaRenderer>()),
    }
}

/// Resolve the effective [`AcaciaRenderer`] for an output after layering
/// [`crate::CameraRenderOverrides`] above the camera's assigned renderer.
pub(super) fn resolve_output_pipeline(
    world: &mut World,
    renderer: Option<AssetId>,
    kind: Option<CameraSourceKind>,
) -> AcaciaRenderer {
    let mut pipeline = with_output_pipeline(world, renderer, kind, Clone::clone);
    let overrides = world
        .get_resource::<crate::camera_overrides::CurrentCameraRenderOverrides>()
        .map(|current| current.0.clone())
        .unwrap_or_default();
    if overrides.is_empty() {
        return pipeline;
    }
    for (feature_id, &enabled) in &overrides.feature_enabled {
        let Some(entry) = pipeline.entry(feature_id) else {
            continue;
        };
        if enabled {
            pipeline.set_feature_enabled(feature_id, true);
        } else if !entry.feature.handles_camera_override_disable() {
            pipeline.set_feature_enabled(feature_id, false);
        }
    }
    let camera_kind = kind.unwrap_or(CameraSourceKind::Camera3D);
    for (feature_id, settings_map) in &overrides.feature_settings {
        let Some(existing) = pipeline.entry(feature_id).cloned() else {
            continue;
        };
        if existing.feature.handles_camera_override_settings() {
            continue;
        }
        let mut merged = existing.settings.clone();
        let mut valid = true;
        for (key, value) in settings_map {
            match crate::camera_overrides::setting_value_to_binary_value(value) {
                Ok(encoded) => {
                    merged.insert(key.clone(), encoded);
                }
                Err(error) => {
                    tracing::warn!("camera override setting {feature_id}.{key} skipped: {error}");
                    valid = false;
                    break;
                }
            }
        }
        if !valid {
            continue;
        }
        let Ok(encoded_key) = acacia_binary::binary_value::encode(&acacia_binary::Value::Table(merged.clone())) else {
            continue;
        };
        let cached = world
            .get_resource_mut::<crate::camera_overrides::CameraOverrideFeatureCache>()
            .and_then(|mut cache| cache.get(feature_id, camera_kind, &encoded_key));
        let feature = if let Some(feature) = cached {
            feature
        } else {
            let constructed = world
                .get_resource::<crate::config::RenderFeatureConstructorRegistry>()
                .and_then(|registry| match registry.construct(feature_id, &merged, camera_kind) {
                    Ok(feature) => Some(Arc::from(feature)),
                    Err(error) => {
                        tracing::warn!("camera override setting for {feature_id} failed: {error}");
                        None
                    }
                });
            let Some(feature) = constructed else {
                continue;
            };
            if world
                .get_resource::<crate::camera_overrides::CameraOverrideFeatureCache>()
                .is_none()
            {
                world.insert_resource(crate::camera_overrides::CameraOverrideFeatureCache::default());
            }
            world
                .resource_mut::<crate::camera_overrides::CameraOverrideFeatureCache>()
                .insert(feature_id.clone(), camera_kind, encoded_key, Arc::clone(&feature));
            feature
        };
        let mut replacement = crate::pipeline::FeatureEntry::from_arc(feature, existing.enabled());
        replacement.event = existing.event;
        replacement.order = existing.order;
        replacement.settings = merged;
        pipeline.replace_entry(replacement);
    }
    pipeline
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
    let viewport = resolve_output_viewport_pixels(output, width, height);
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    Some(resolve_render_extent(
        viewport,
        &output_target_settings(&settings, output.capture),
        output.render_extent,
        output.capture,
        device_max_dimension(world),
    ))
}

fn clamp_render_extent(width: u32, height: u32, max_dimension: u32) -> (u32, u32) {
    let (width, height) = (width.max(1), height.max(1));
    let max_dimension = max_dimension.max(1);
    if width <= max_dimension && height <= max_dimension {
        return (width, height);
    }
    let scale = (max_dimension as f64) / (width.max(height) as f64);
    let side = |length: u32| ((length as f64 * scale).round() as u32).clamp(1, max_dimension);
    (side(width), side(height))
}

fn resolve_output_viewport_pixels(
    output: &RenderOutputDescriptor,
    target_width: u32,
    target_height: u32,
) -> crate::camera::CameraViewportPixels {
    let target_width = target_width.max(1);
    let target_height = target_height.max(1);
    match output.viewport_pixels {
        Some(px) => {
            let x = px.x.min(target_width - 1);
            let y = px.y.min(target_height - 1);
            let width = px.width.max(1).min(target_width - x);
            let height = px.height.max(1).min(target_height - y);
            crate::camera::CameraViewportPixels { x, y, width, height }
        }
        None => crate::engine::viewport_pixel_rect(output.viewport, target_width, target_height),
    }
}

fn resolve_render_extent(
    viewport: crate::camera::CameraViewportPixels,
    target_settings: &RenderTargetSettings,
    render_extent: Option<(u32, u32)>,
    capture: bool,
    max_dimension: u32,
) -> (u32, u32) {
    if !capture && let Some((width, height)) = render_extent {
        clamp_render_extent(width, height, max_dimension)
    } else {
        target_settings.scaled_extent(viewport.width, viewport.height, max_dimension)
    }
}

/// Size `graph` for `viewport`: its output is the viewport, and the targets
/// it draws are the viewport at the render scale, within `max_dimension`.
pub(crate) fn configure_graph_extents(
    graph: &mut RhiRenderGraph,
    viewport: crate::camera::CameraViewportPixels,
    target_settings: &RenderTargetSettings,
    max_dimension: u32,
) {
    configure_graph_extents_for_output(graph, viewport, target_settings, None, false, max_dimension);
}

fn configure_graph_extents_for_output(
    graph: &mut RhiRenderGraph,
    viewport: crate::camera::CameraViewportPixels,
    target_settings: &RenderTargetSettings,
    render_extent: Option<(u32, u32)>,
    capture: bool,
    max_dimension: u32,
) {
    graph.set_native_output_rect(viewport.x, viewport.y, viewport.width, viewport.height);
    let (render_width, render_height) =
        resolve_render_extent(viewport, target_settings, render_extent, capture, max_dimension);
    graph.set_viewport_rect(viewport.x, viewport.y, render_width, render_height);
}

pub fn drive_render_pipeline<P>(
    world: &mut World,
    prepare: impl FnOnce(&mut World) -> Result<P, Box<dyn std::error::Error + Send + Sync>>,
    render: impl FnOnce(&mut World, &mut RenderFrame<'_>, P),
) {
    drive_render_pipeline_owned(world, prepare, |world, mut frame, plan| render(world, &mut frame, plan));
}

fn drive_render_pipeline_owned<P>(
    world: &mut World,
    prepare: impl FnOnce(&mut World) -> Result<P, Box<dyn std::error::Error + Send + Sync>>,
    render: impl FnOnce(&mut World, RenderFrame<'_>, P),
) {
    let Some(frame_target) = world.get_resource::<FrameTarget>().map(|target| target.clone()) else {
        return;
    };
    for (name, missing) in [
        ("GpuDevice", world.get_resource::<GpuDevice>().is_none()),
        ("RenderGraph", world.get_resource::<RhiRenderGraph>().is_none()),
        ("AcaciaRenderer", world.get_resource::<AcaciaRenderer>().is_none()),
    ] {
        if missing {
            frame_target.record_render_failure(Box::new(RenderDriverError::MissingResource(name)));
            return;
        }
    }
    if !world
        .get_resource::<CameraRenderers>()
        .as_deref()
        .is_some_and(CameraRenderers::is_assembled)
    {
        frame_target.record_render_failure(Box::new(RenderDriverError::RenderersNotAssembled));
        return;
    }
    let target_settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();

    render_admitted_frame_owned(world, &frame_target, &target_settings, prepare, render);
}

/// Execute one admitted attempt. Preparation owns its data and releases every
/// world/store borrow before frame passes begin.
#[cfg(test)]
fn render_admitted_frame<P>(
    world: &mut World,
    frame_target: &FrameTarget,
    target_settings: &RenderTargetSettings,
    prepare: impl FnOnce(&mut World) -> Result<P, Box<dyn std::error::Error + Send + Sync>>,
    render: impl FnOnce(&mut World, &mut RenderFrame<'_>, P),
) {
    render_admitted_frame_owned(
        world,
        frame_target,
        target_settings,
        prepare,
        |world, mut frame, plan| {
            render(world, &mut frame, plan);
        },
    );
}

fn render_admitted_frame_owned<P>(
    world: &mut World,
    frame_target: &FrameTarget,
    target_settings: &RenderTargetSettings,
    prepare: impl FnOnce(&mut World) -> Result<P, Box<dyn std::error::Error + Send + Sync>>,
    render: impl FnOnce(&mut World, RenderFrame<'_>, P),
) {
    world.remove_resource::<crate::FrameRenderViews>();
    #[cfg(feature = "profiler")]
    let stage = acacia_profiler::scope::ScopeGuard::new_static("render.prepare");
    let plan = match prepare(world) {
        Ok(plan) => plan,
        Err(error) => {
            frame_target.record_render_failure(error);
            return;
        }
    };
    #[cfg(feature = "profiler")]
    drop(stage);
    let mut graph = world.remove_resource::<RhiRenderGraph>().unwrap();
    let staged = crate::output_stage::begin(world, frame_target);
    {
        let target = staged
            .as_ref()
            .map_or(frame_target, crate::output_stage::StagedFrame::target);
        let frame = RenderFrame::begin(world, &mut graph, target, target_settings);
        crate::pipeline_events::emit_render_pipeline_event(
            world,
            &crate::pipeline_events::RenderPipelineEvent::frame(
                crate::pipeline_events::RenderPipelineEventKind::BeginFrameRendering,
            ),
        );
        render(world, frame, plan);
        crate::pipeline_events::emit_render_pipeline_event(
            world,
            &crate::pipeline_events::RenderPipelineEvent::frame(
                crate::pipeline_events::RenderPipelineEventKind::EndFrameRendering,
            ),
        );
    }
    world.insert_resource(graph);
    // The stage follows EndFrameRendering, so it reads the frame as the last
    // pass of any output that writes FRAME_TARGET_GRAPH_OUTPUT left it, such
    // as the sprites_upscale pass of a 2D camera's virtual resolution.
    if let Some(staged) = staged {
        #[cfg(feature = "profiler")]
        let _scope = acacia_profiler::scope::ScopeGuard::new_static("render.output_stage");
        crate::output_stage::finish(world, staged, frame_target);
    }
    #[cfg(feature = "profiler")]
    let _scope = acacia_profiler::scope::ScopeGuard::new_static("render.screen_capture");
    // After the output stage, so a capture copies the frame the screen shows.
    crate::screen_capture::capture_screen(world, frame_target);
}

/// The `Render` system: renders the cameras of every kind registered through
/// [`CameraRenderers::register_kind_cameras`] by priority, the earlier kind
/// first at equal priority, after the frame steps of
/// [`RenderOutputPreparers`]. When a [`RenderPipelineHost`] is installed,
/// delegates the frame to its [`AcaciaRenderPipeline::render`] override,
/// applying [`RenderPipelineOverridePolicy`] if the override fails. The default
/// output renders first when the first kind has no camera, or alone when no
/// kind is registered.
pub fn render_pipeline_system(world: &mut World) {
    drive_render_pipeline_owned(world, cameras::prepare_frame, render_planned_cameras);
}

fn render_planned_cameras(world: &mut World, engine_frame: RenderFrame<'_>, cameras: Vec<FrameCamera>) {
    let host = world.get_resource::<RenderPipelineHost>().map(|host| host.clone());
    let Some(host) = host else {
        let mut frame = AcaciaRenderPipelineFrame::new(world, engine_frame, cameras);
        frame.render_cameras();
        return;
    };
    let policy = RenderPipelineOverridePolicy::resolve(world, engine_frame.frame_target.kind);
    let mut frame = AcaciaRenderPipelineFrame::new(world, engine_frame, cameras);
    if let Err(error) = host.render_frame(&mut frame) {
        frame.record_override_failure(error, policy);
    }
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
    let handle: acacia_rhi::Handle<RenderTextureEntry> =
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
pub(crate) fn install_output_context_for_test(world: &mut World, output: &RenderOutputDescriptor) {
    warmup::install_output_context(world, output);
}

#[cfg(test)]
#[path = "tests/driver/mod.rs"]
mod tests;
