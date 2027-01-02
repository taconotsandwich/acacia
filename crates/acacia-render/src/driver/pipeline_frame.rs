//! Custom render pipeline trait, narrowed script frame, host callback, and
//! override fallback diagnostics.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use acacia_core::Entity;
use acacia_ecs::{Resource, World};

use crate::camera_source::CameraSourceKind;
use crate::culling::{CullingParams, CullingResults, KindCuller, culling_results_from_visible};
use crate::error::RenderGraphError;
use crate::frame_target::FrameTargetKind;
use crate::render_graph::{RenderGraph, RenderGraphContext};
use crate::script_feature::AcaciaRenderCamera;

use super::cameras::FrameCamera;
use super::{PlannedOutput, RenderFrame, RenderOutputPreparers, output_target_settings, resolve_output_target};

const MAX_PIPELINE_DIAGNOSTICS: usize = 64;

/// Custom render pipeline controlling how each frame renders its cameras and
/// declared frame passes.
///
/// The default implementation renders every planned camera in priority order
/// through [`AcaciaRenderPipelineFrame::render_cameras`].
pub trait AcaciaRenderPipeline: Send + 'static {
    /// Render one frame through `frame`.
    fn render(&mut self, frame: &mut AcaciaRenderPipelineFrame<'_>) {
        frame.render_cameras();
    }
}

/// Narrow per-frame handle passed to [`AcaciaRenderPipeline::render`].
///
/// Exposes only the script-facing frame operations: inspecting the planned
/// cameras, rendering all cameras or an individual camera, and executing
/// [`RenderGraph`] passes natively.
pub struct AcaciaRenderPipelineFrame<'a> {
    world: &'a mut World,
    frame: RenderFrame<'a>,
    planned_cameras: Vec<FrameCamera>,
    script_cameras: Vec<AcaciaRenderCamera>,
    before_cameras_ran: bool,
}

impl<'a> AcaciaRenderPipelineFrame<'a> {
    pub(crate) fn new(world: &'a mut World, frame: RenderFrame<'a>, planned_cameras: Vec<FrameCamera>) -> Self {
        let script_cameras = planned_cameras
            .iter()
            .map(|camera| {
                let (width, height) = resolve_output_target(world, frame.frame_target, camera.output.target_texture)
                    .map(|(_, width, height)| (width, height))
                    .unwrap_or((frame.frame_target.width, frame.frame_target.height));
                let viewport = crate::engine::viewport_pixel_rect(camera.output.viewport, width.max(1), height.max(1));
                let (render_width, render_height) =
                    output_target_settings(frame.target_settings, camera.output.capture).scaled_extent(
                        viewport.width,
                        viewport.height,
                        crate::target_settings::device_max_dimension(world),
                    );
                AcaciaRenderCamera::new(render_width, render_height)
                    .with_entity(camera.output.camera_entity)
                    .with_kind(camera.output.kind)
                    .with_is_main(camera.output.is_main_camera)
                    .with_viewport(camera.output.viewport)
                    .with_culling_mask(camera.output.culling_mask)
                    .with_is_capture(camera.output.capture)
                    .with_clear_mode(camera.output.clear_mode)
                    .with_renderer(
                        super::resolved_renderer_id(world, camera.output.renderer, camera.output.kind)
                            .map(acacia_core::AssetRef::new),
                    )
            })
            .collect();
        Self {
            world,
            frame,
            planned_cameras,
            script_cameras,
            before_cameras_ran: false,
        }
    }

    /// The cameras planned for this frame, in default render order.
    pub fn cameras(&self) -> &[AcaciaRenderCamera] {
        &self.script_cameras
    }

    /// Render every planned camera in default priority order.
    pub fn render_cameras(&mut self) {
        self.plan_once_per_frame_for_all_cameras();
        self.ensure_before_cameras_ran();
        let count = self.planned_cameras.len();
        for index in 0..count {
            let _ = self.render_planned_index(index);
        }
    }

    /// Render a single camera from this frame.
    ///
    /// Returns `true` when `camera` matched a planned camera and its output
    /// rendered cleanly, or `false` when it is not part of this frame or failed
    /// to render.
    pub fn render_camera(&mut self, camera: &AcaciaRenderCamera) -> bool {
        let index = self
            .script_cameras
            .iter()
            .position(|planned| planned == camera)
            .or_else(|| self.find_camera_index(camera.entity(), camera.kind()));
        let Some(index) = index else {
            return false;
        };
        self.ensure_before_cameras_ran();
        self.render_planned_index(index)
    }

    /// Perform frustum and layer-mask visibility culling against the current
    /// world using `params`.
    pub fn cull(&mut self, params: CullingParams) -> CullingResults {
        if !params.view_matrix().is_finite() || !params.projection_matrix().is_finite() {
            return culling_results_from_visible(Vec::new(), &params);
        }
        let cullers: Vec<KindCuller> = self
            .world
            .get_resource::<crate::pipeline::CameraRenderers>()
            .map(|renderers| renderers.cullers_for(params.kind()))
            .unwrap_or_default();
        let mut visible = Vec::new();
        for culler in cullers {
            visible.extend(culler(self.world, &params));
        }
        culling_results_from_visible(visible, &params)
    }

    /// Build and execute passes natively on this frame's render graph.
    pub fn execute_graph(
        &mut self,
        build: impl FnOnce(&mut RenderGraph, &RenderGraphContext<'_>) -> Result<(), RenderGraphError>,
    ) -> Result<(), RenderGraphError> {
        self.frame.execute_script_graph(self.world, build)
    }

    pub(crate) fn begin_script_graph(&mut self) -> (RenderGraph, crate::render_graph::RenderGraphContextDesc) {
        self.frame.begin_script_graph(self.world)
    }

    pub(crate) fn finish_script_graph(&mut self, graph: RenderGraph) -> Result<(), RenderGraphError> {
        self.frame.finish_script_graph(self.world, graph)
    }

    fn plan_once_per_frame_for_all_cameras(&mut self) {
        self.frame.plan(
            self.world,
            self.planned_cameras
                .iter()
                .map(|camera| PlannedOutput::from(&camera.output)),
        );
    }

    fn ensure_before_cameras_ran(&mut self) {
        if self.before_cameras_ran {
            return;
        }
        self.before_cameras_ran = true;
        #[cfg(feature = "profiler")]
        let _scope = acacia_profiler::scope::ScopeGuard::new_static("render.before_cameras");
        let steps = self
            .world
            .get_resource::<RenderOutputPreparers>()
            .map(|preparers| preparers.before_cameras.clone())
            .unwrap_or_default();
        for step in steps {
            step(self.world, &mut self.frame);
        }
    }

    fn find_camera_index(&self, entity: Option<Entity>, kind: Option<CameraSourceKind>) -> Option<usize> {
        self.script_cameras
            .iter()
            .position(|planned| planned.entity() == entity && (kind.is_none() || planned.kind() == kind))
    }

    fn render_planned_index(&mut self, index: usize) -> bool {
        let Some(camera) = self.planned_cameras.get(index) else {
            return false;
        };
        #[cfg(feature = "profiler")]
        let _scope = acacia_profiler::scope::ScopeGuard::new_static("render.camera");
        let output = camera.output.clone();
        let render = camera.render;
        match render {
            Some(render_fn) => {
                self.frame.clear_last_output_succeeded();
                render_fn(self.world, &mut self.frame, output);
                self.frame.last_output_succeeded()
            }
            None => self.frame.render_output(self.world, output),
        }
    }

    pub(crate) fn fallback_to_default_cameras(&mut self) {
        self.frame.reset_for_fallback();
        self.render_cameras();
    }

    pub(crate) fn record_override_failure(
        &mut self,
        error: RenderPipelineOverrideError,
        policy: RenderPipelineOverridePolicy,
    ) {
        let fell_back_to_default = policy == RenderPipelineOverridePolicy::FallbackToDefault;
        let diagnostic = RenderPipelineOverrideDiagnostic {
            error: error.clone(),
            fell_back_to_default,
        };
        tracing::error!("custom render pipeline failed: {diagnostic}");
        if let Some(mut diagnostics) = self.world.get_resource_mut::<RenderPipelineDiagnostics>() {
            diagnostics.record(diagnostic);
        } else {
            let mut diagnostics = RenderPipelineDiagnostics::default();
            diagnostics.record(diagnostic);
            self.world.insert_resource(diagnostics);
        }
        if fell_back_to_default {
            self.fallback_to_default_cameras();
        } else {
            self.frame.frame_target.record_render_failure(Box::new(error));
        }
    }
}

/// Render a planned camera of `frame` selected by optional index or `(entity, kind)`.
///
/// Returns `None` if no planned camera matches, or `Some(succeeded)` with the
/// camera output's render status. Used by the C ABI bridge without widening
/// [`AcaciaRenderPipelineFrame`]'s script method set.
pub fn frame_render_camera_by_address(
    frame: &mut AcaciaRenderPipelineFrame<'_>,
    camera_index: Option<usize>,
    entity: Option<Entity>,
    kind: Option<CameraSourceKind>,
) -> Option<bool> {
    let index = match camera_index {
        Some(index) => {
            if index >= frame.planned_cameras.len() {
                return None;
            }
            index
        }
        None => frame.find_camera_index(entity, kind)?,
    };
    frame.ensure_before_cameras_ran();
    Some(frame.render_planned_index(index))
}

/// Typed failure reported when an overridden [`AcaciaRenderPipeline::render`]
/// panics or aborts with an error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RenderPipelineOverrideError {
    #[error("custom render pipeline panicked: {detail}")]
    Panicked { detail: String },
    #[error("custom render pipeline aborted: {detail}")]
    ExecutionAborted { detail: String },
}

/// Diagnostic recorded when an overridden [`AcaciaRenderPipeline::render`] fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderPipelineOverrideDiagnostic {
    pub error: RenderPipelineOverrideError,
    pub fell_back_to_default: bool,
}

impl std::fmt::Display for RenderPipelineOverrideDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.fell_back_to_default {
            write!(f, "{}; fell back to default render_cameras", self.error)
        } else {
            self.error.fmt(f)
        }
    }
}

/// Bounded record of overridden [`AcaciaRenderPipeline::render`] failures.
#[derive(Debug, Default, Clone)]
pub struct RenderPipelineDiagnostics {
    entries: Vec<RenderPipelineOverrideDiagnostic>,
}

impl Resource for RenderPipelineDiagnostics {}

impl RenderPipelineDiagnostics {
    pub fn record(&mut self, diagnostic: RenderPipelineOverrideDiagnostic) {
        if self.entries.len() >= MAX_PIPELINE_DIAGNOSTICS {
            self.entries.remove(0);
        }
        self.entries.push(diagnostic);
    }

    pub fn entries(&self) -> &[RenderPipelineOverrideDiagnostic] {
        &self.entries
    }

    pub fn take(&mut self) -> Vec<RenderPipelineOverrideDiagnostic> {
        std::mem::take(&mut self.entries)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Policy governing how [`crate::render_pipeline_system`] handles a failing
/// overridden [`AcaciaRenderPipeline::render`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenderPipelineOverridePolicy {
    /// Record the failure on [`crate::FrameTarget`] without falling back.
    #[default]
    FailFrame,
    /// Record a diagnostic in [`RenderPipelineDiagnostics`], clear any partial
    /// failure state, and fall back to default [`AcaciaRenderPipelineFrame::render_cameras`].
    FallbackToDefault,
}

impl Resource for RenderPipelineOverridePolicy {}

impl RenderPipelineOverridePolicy {
    pub(crate) fn resolve(world: &World, target_kind: FrameTargetKind) -> Self {
        if let Some(policy) = world.get_resource::<Self>() {
            return *policy;
        }
        match target_kind {
            FrameTargetKind::EditorViewport | FrameTargetKind::GameView | FrameTargetKind::Thumbnail => {
                Self::FallbackToDefault
            }
            FrameTargetKind::Swapchain | FrameTargetKind::Picking | FrameTargetKind::Test => Self::FailFrame,
        }
    }
}

/// Host callback invoked by [`crate::render_pipeline_system`] to run a custom
/// render pipeline (Rust or C#) for each frame.
pub trait RenderPipelineCallback: Send + Sync + 'static {
    fn render_frame(&self, frame: &mut AcaciaRenderPipelineFrame<'_>) -> Result<(), RenderPipelineOverrideError>;
}

/// ECS resource holding the installed custom render pipeline host callback.
#[derive(Clone)]
pub struct RenderPipelineHost {
    callback: Arc<dyn RenderPipelineCallback>,
}

impl Resource for RenderPipelineHost {}

impl RenderPipelineHost {
    pub fn new(callback: Arc<dyn RenderPipelineCallback>) -> Self {
        Self { callback }
    }

    pub fn render_frame(&self, frame: &mut AcaciaRenderPipelineFrame<'_>) -> Result<(), RenderPipelineOverrideError> {
        match catch_unwind(AssertUnwindSafe(|| self.callback.render_frame(frame))) {
            Ok(result) => result,
            Err(payload) => Err(RenderPipelineOverrideError::Panicked {
                detail: panic_payload_message(payload.as_ref()),
            }),
        }
    }
}

struct RustRenderPipelineAdapter<P> {
    pipeline: Mutex<P>,
}

impl<P: AcaciaRenderPipeline> RenderPipelineCallback for RustRenderPipelineAdapter<P> {
    fn render_frame(&self, frame: &mut AcaciaRenderPipelineFrame<'_>) -> Result<(), RenderPipelineOverrideError> {
        let mut guard = self.pipeline.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.render(frame);
        Ok(())
    }
}

/// Install a host callback that overrides [`crate::render_pipeline_system`]'s
/// frame loop for Rust or C# custom render pipelines.
pub fn install_render_pipeline_host(world: &mut World, callback: Arc<dyn RenderPipelineCallback>) {
    world.insert_resource(RenderPipelineHost::new(callback));
}

/// Install a Rust [`AcaciaRenderPipeline`] implementation as the active frame
/// pipeline for `world`.
pub fn install_render_pipeline<P: AcaciaRenderPipeline>(world: &mut World, pipeline: P) {
    install_render_pipeline_host(
        world,
        Arc::new(RustRenderPipelineAdapter {
            pipeline: Mutex::new(pipeline),
        }),
    );
}

/// Remove any installed custom render pipeline host so `world` reverts to the
/// default camera render loop.
pub fn clear_render_pipeline_host(world: &mut World) {
    world.remove_resource::<RenderPipelineHost>();
}

fn panic_payload_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic payload".to_owned()
    }
}
