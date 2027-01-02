//! Temporal anti-aliasing of the 3D scene colour.
//!
//! [`AcaciaTemporalAntiAliasingFeature`] jitters the projection of each view its pipeline
//! draws (see [`AcaciaRenderFeature::jitter`]) and adds one pass,
//! `temporal_resolve`, which resolves the latest scene colour against the
//! view's history into [`TEMPORAL_HDR`] and publishes it as the scene
//! colour. The graph keeps `temporal_hdr` in the view's
//! [`ViewHistoryStore`](acacia_render::ViewHistoryStore), and the next frame
//! of the same view reads it back as its history.
//!
//! The resolve rebuilds each pixel from the jittered 3x3 around it, follows
//! the closest surface there back to the previous frame through
//! [`MOTION`] (or the camera's own motion where no object moved), reads the
//! history there (bilinear at low quality, Catmull-Rom above), holds it to
//! the colours of the 3x3 (a min/max box, or at high quality a variance
//! clip in YCoCg) and blends a fraction of this frame into it, weighed down
//! by brightness against flicker. The history carries the pre-exposure of
//! the frame that drew it, and is rescaled by the ratio of this frame's to
//! it, so a change of exposure leaves it in place. The pixels the output
//! marks in [`REACTIVE`], drawn without the jitter and without motion,
//! take that share of themselves from this frame's own texel.

pub(crate) mod gpu;

use acacia_core::{SettingBlock, SettingSchema};
use acacia_render::config::FeatureSettingError;
use acacia_render::config::settings::{enum_field, f32_field, setting_enum, setting_f32};
use std::sync::{Arc, Mutex, PoisonError};

use acacia_ecs::World;
use acacia_gpu::{GpuDevice, GpuError, GpuTextureId, api::ShaderArtifactPackage};
use acacia_render::RenderPassEvent;
use acacia_render::camera::{CurrentRenderCameraOutput, CurrentRenderView};
use acacia_render::engine::NativeRenderFeature;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot, RenderingPath};
use acacia_render::motion::MOTION;
use acacia_render::reactive::REACTIVE;
use acacia_render::{CurrentViewHistory, RenderTargetSettings, ResourceSizing, engine::RhiRenderGraph};
use acacia_rhi::TextureFormat;
use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};
use crate::uniforms::TemporalAaParamsGpu;
use gpu::{ResolvePipeline, ResolveViews, depth_view, params_buffer, resolve_bind_group, texture_view};

/// The id of [`AcaciaTemporalAntiAliasingFeature`].
pub const TEMPORAL_ANTI_ALIASING: &str = "acacia::temporal_anti_aliasing";
/// The resolved scene colour, which the feature publishes and keeps.
pub const TEMPORAL_HDR: &str = "temporal_hdr";
/// The view's previous `temporal_hdr`, imported into this frame's graph.
const HISTORY: &str = "temporal_history";
const DEPTH: &str = "depth";

/// How carefully the resolve reads and holds the history.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum TemporalAntiAliasingQuality {
    /// A Catmull-Rom history held to the 3x3's min/max box.
    #[default]
    Medium = 0,
    /// A bilinear history held to the 3x3's min/max box.
    Low = 1,
    /// A Catmull-Rom history clipped to the 3x3's variance in YCoCg.
    High = 2,
}

impl TemporalAntiAliasingQuality {
    /// The quality the authored setting `value` names: 0 medium, 1 low, 2
    /// high.
    pub(crate) fn from_index(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::Medium),
            1 => Some(Self::Low),
            2 => Some(Self::High),
            _ => None,
        }
    }

    /// The level the resolve shader reads: the history tap and the clamp
    /// grow with it.
    pub(crate) const fn shader_level(self) -> u32 {
        match self {
            Self::Low => 0,
            Self::Medium => 1,
            Self::High => 2,
        }
    }
}

/// Runtime settings for [`AcaciaTemporalAntiAliasingFeature`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemporalAntiAliasingConfig {
    pub quality: TemporalAntiAliasingQuality,
    /// How much the resolve sharpens this frame's colour before it blends
    /// it in, from 0 (none) to 1.
    pub sharpness: f32,
    /// The share of this frame in the blend, from 0.01 to 1: lower
    /// converges smoother and slower.
    pub current_frame_weight: f32,
    /// How much brighter samples are weighed down, from 0 to 1, so a lone
    /// bright sample does not flicker.
    pub anti_flicker: f32,
}

impl Default for TemporalAntiAliasingConfig {
    fn default() -> Self {
        Self {
            quality: TemporalAntiAliasingQuality::Medium,
            sharpness: 0.0,
            current_frame_weight: 0.1,
            anti_flicker: 0.5,
        }
    }
}

/// Resolves the scene colour of every view its pipeline draws over frames,
/// from a projection jittered by a sub-pixel amount each frame.
pub struct AcaciaTemporalAntiAliasingFeature {
    config: TemporalAntiAliasingConfig,
    /// The resolve pipeline, keyed on the format and sample count of
    /// `temporal_hdr`.
    pipeline: Arc<PostPipelineCell<ResolvePipeline>>,
}

impl AcaciaTemporalAntiAliasingFeature {
    pub fn new() -> Self {
        Self::with_config(TemporalAntiAliasingConfig::default())
    }

    pub fn with_config(config: TemporalAntiAliasingConfig) -> Self {
        Self {
            config,
            pipeline: PostPipelineCell::new(),
        }
    }

    pub fn config(&self) -> TemporalAntiAliasingConfig {
        self.config
    }
}

impl Default for AcaciaTemporalAntiAliasingFeature {
    fn default() -> Self {
        Self::new()
    }
}

/// What the feature holds for each view: the pre-exposure of the view's
/// last frame, which its history carries.
#[derive(Default)]
pub(crate) struct TemporalAaState {
    pre_exposure: Mutex<Option<f32>>,
}

impl TemporalAaState {
    /// Record `pre_exposure` as this frame's, and return what the history
    /// is scaled by to carry it: its ratio to the last frame's when the
    /// view `continues` its history, else 1.
    pub(crate) fn exposure_ratio(&self, pre_exposure: f32, continues: bool) -> f32 {
        let previous = self
            .pre_exposure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(pre_exposure);
        match previous {
            Some(previous) if continues && previous > 0.0 => {
                let ratio = pre_exposure / previous;
                if ratio.is_finite() && ratio > 0.0 { ratio } else { 1.0 }
            }
            _ => 1.0,
        }
    }
}

/// Whether `view_projection` projects in perspective: an orthographic one
/// keeps w at 1.
pub(crate) fn is_perspective(view_projection: Mat4) -> bool {
    view_projection.row(3) != Vec4::W
}

/// Where the camera of the perspective `view_projection` sits: the point
/// it maps to w = 0 and nowhere on screen. Zero for an orthographic one,
/// whose position the resolve has no use for.
pub(crate) fn camera_position(view_projection: Mat4) -> Vec3 {
    if !is_perspective(view_projection) {
        return Vec3::ZERO;
    }
    let point = view_projection.inverse() * Vec4::Z;
    let position = point.truncate() / point.w;
    if position.is_finite() { position } else { Vec3::ZERO }
}

/// The resolve's parameters for the view being rendered, all but the texel
/// size, which the pass reads off the scene colour.
pub(crate) fn resolve_params(
    config: TemporalAntiAliasingConfig,
    view: &CurrentRenderView,
    exposure_ratio: f32,
    history_valid: bool,
    has_motion: bool,
    has_reactive: bool,
) -> TemporalAaParamsGpu {
    TemporalAaParamsGpu {
        inv_view_proj: view.view_projection.inverse(),
        unjittered_view_proj: view.unjittered_view_projection,
        prev_view_proj: view.previous_view_projection,
        camera_position: camera_position(view.unjittered_view_projection),
        perspective: u32::from(is_perspective(view.unjittered_view_projection)),
        jitter: view.jitter,
        texel_size: Vec2::ZERO,
        current_frame_weight: config.current_frame_weight.clamp(0.01, 1.0),
        sharpness: config.sharpness.clamp(0.0, 1.0),
        anti_flicker: config.anti_flicker.clamp(0.0, 1.0),
        exposure_ratio,
        quality: config.quality.shader_level(),
        history_valid: u32::from(history_valid),
        has_motion: u32::from(has_motion),
        has_reactive: u32::from(has_reactive),
    }
}

/// The baked shader package the resolve draws with, which a world without
/// a shader library lacks.
type Package = Option<Arc<ShaderArtifactPackage>>;

impl AcaciaRenderFeature for AcaciaTemporalAntiAliasingFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        TEMPORAL_ANTI_ALIASING
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::PostProcessing)
    }

    fn order(&self) -> i32 {
        0
    }

    fn name(&self) -> &str {
        "Temporal Anti-Aliasing"
    }

    fn description(&self) -> &str {
        "Resolves the 3D scene colour over frames from a jittered projection"
    }

    fn jitter(&self) -> bool {
        true
    }

    fn reads_motion(&self) -> bool {
        true
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let scene = graph.scene_color().to_owned();
            if !graph.has_resource(&scene) || !graph.has_resource(DEPTH) {
                return;
            }
            let Some(view) = world.get_resource::<CurrentRenderView>().map(|view| *view) else {
                return;
            };
            if !self.draws_in_output(world) {
                return;
            }
            let pre_exposure = world
                .get_resource::<CurrentRenderCameraOutput>()
                .map_or(1.0, |output| output.pre_exposure);
            let history = world
                .get_resource::<CurrentViewHistory>()
                .map(|history| history.clone());
            let previous = history
                .as_ref()
                .filter(|history| history.is_valid())
                .and_then(|history| history.texture(TEMPORAL_HDR));
            let exposure_ratio = history.as_ref().map_or(1.0, |history| {
                history
                    .state()
                    .get_or_default::<TemporalAaState>()
                    .exposure_ratio(pre_exposure, previous.is_some())
            });
            if let Some(previous) = previous {
                graph.import_texture(HISTORY, previous);
            }
            if let Some(history) = history.as_ref() {
                let convergence = history.state().get_or_default::<acacia_render::RenderConvergence>();
                if previous.is_none() || (exposure_ratio - 1.0).abs() > 0.001 {
                    convergence.invalidate();
                }
                let (_, _, width, height) = graph.native_output_rect();
                let phases = acacia_render::jitter::jitter_phase_count(
                    (graph.viewport_width(), graph.viewport_height()),
                    (width, height),
                );
                let weight = self.config.current_frame_weight.clamp(0.01, 1.0);
                let samples = if weight >= 1.0 {
                    1.0
                } else {
                    0.01_f64.ln() / (1.0 - f64::from(weight)).ln()
                };
                let frames = (samples * f64::from(phases) / f64::from(acacia_render::jitter::JITTER_PHASES))
                    .ceil()
                    .max(f64::from(phases)) as u32;
                let completed = convergence.stable_frames().saturating_add(1).min(u64::from(u32::MAX)) as u32;
                convergence.request_frames(frames.saturating_sub(completed));
            }
            let params = resolve_params(
                self.config,
                &view,
                exposure_ratio,
                previous.is_some(),
                graph.has_resource(MOTION),
                graph.has_resource(REACTIVE),
            );
            let package = crate::shader_package::fixed(world, "temporal_aa").map(Arc::new);
            let hdr_format = hdr_format(world);
            add_resolve_pass(graph, hdr_format, params, previous, Arc::clone(&self.pipeline), package);
            graph.keep_texture(TEMPORAL_HDR);
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaTemporalAntiAliasingFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth(DEPTH.into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(TEMPORAL_HDR.into())]
    }

    fn warm(&self, world: &World, _path: RenderingPath) -> Result<(), acacia_render::PipelineWarmupError> {
        if !self.draws_in_output(world) {
            return Ok(());
        }
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return Ok(());
        };
        let package = crate::shader_package::fixed(world, "temporal_aa").ok_or(
            acacia_render::PipelineWarmupError::MissingResource("temporal_resolve: baked shader package is missing"),
        )?;
        resolve_pipeline(&self.pipeline, &gpu, &package, hdr_format(world), 1)?;
        Ok(())
    }

    fn settings_schema(&self) -> SettingSchema {
        SettingSchema::new(
            self.id().to_owned(),
            vec![
                enum_field("quality", 0, &["Medium", "Low", "High"]),
                f32_field("sharpness", 0.0, Some(0.0), Some(1.0)),
                f32_field("current_frame_weight", 0.1, Some(0.01), Some(1.0)),
                f32_field("anti_flicker", 0.5, Some(0.0), Some(1.0)),
            ],
        )
        .expect("temporal anti-aliasing settings schema")
    }

    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        let quality = u32::try_from(setting_enum(settings, "quality")?)
            .ok()
            .and_then(TemporalAntiAliasingQuality::from_index)
            .unwrap_or_default();
        self.config = TemporalAntiAliasingConfig {
            quality,
            sharpness: setting_f32(settings, "sharpness")?,
            current_frame_weight: setting_f32(settings, "current_frame_weight")?,
            anti_flicker: setting_f32(settings, "anti_flicker")?,
        };
        Ok(())
    }

    fn draws_in_output(&self, world: &World) -> bool {
        world
            .get_resource::<CurrentRenderView>()
            .is_some_and(|view| view.space == acacia_render::camera::RenderViewSpace::World3D)
    }
}

fn hdr_format(world: &World) -> TextureFormat {
    world.get_resource::<RenderTargetSettings>().map_or_else(
        || RenderTargetSettings::default().hdr_format,
        |settings| settings.hdr_format,
    )
}

fn resolve_pipeline(
    cell: &PostPipelineCell<ResolvePipeline>,
    gpu: &GpuDevice,
    package: &ShaderArtifactPackage,
    target_format: TextureFormat,
    sample_count: u32,
) -> Result<Arc<ResolvePipeline>, GpuError> {
    cell.get_or_try_build(
        PostPipelineKey {
            device: gpu.id(),
            supports_f16: gpu.supports_f16(),
            target_format,
            sample_count,
        },
        || ResolvePipeline::build(gpu, package, target_format, sample_count),
    )
}

/// Add `temporal_resolve`, which resolves the latest scene colour into
/// `temporal_hdr` and publishes it.
fn add_resolve_pass(
    graph: &mut RhiRenderGraph,
    hdr_format: TextureFormat,
    params: TemporalAaParamsGpu,
    previous: Option<GpuTextureId>,
    cell: Arc<PostPipelineCell<ResolvePipeline>>,
    package: Package,
) {
    let has_motion = params.has_motion != 0;
    let has_reactive = params.has_reactive != 0;
    graph.add_pass("temporal_resolve", move |builder| {
        let scene = builder.read_scene_color();
        let depth_id = builder.read(DEPTH);
        let motion_id = has_motion.then(|| builder.read(MOTION));
        let reactive_id = has_reactive.then(|| builder.read(REACTIVE));
        if previous.is_some() {
            builder.read(HISTORY);
        }
        let target_id = builder.write_color_sized(
            TEMPORAL_HDR,
            hdr_format,
            ResourceSizing::Matching {
                resource: scene,
                scale: 1.0,
            },
        );
        builder.publish_scene_color(TEMPORAL_HDR);
        builder.set_execute(move |context, resources| {
            let Some(package) = package.as_deref() else {
                tracing::warn!("temporal_resolve: baked shader package is missing");
                return;
            };
            let Some(target) = resources.allocations.attachment_handle(target_id) else {
                tracing::warn!("temporal_resolve: {TEMPORAL_HDR} attachment missing");
                return;
            };
            let (Ok(format), Ok(sample_count)) = (
                resources.textures.format(target),
                resources.textures.sample_count(target),
            ) else {
                return;
            };
            let gpu = resources.gpu;
            let Ok(pipeline) = resolve_pipeline(&cell, gpu, package, format, sample_count) else {
                return;
            };
            let Some((scene_view, (width, height))) = texture_view(resources, scene) else {
                tracing::warn!("temporal_resolve: scene colour texture missing");
                return;
            };
            let Some(depth) = depth_view(resources, depth_id) else {
                tracing::warn!("temporal_resolve: {DEPTH} texture missing");
                return;
            };
            // What is not there binds the scene colour, which the shader
            // then does not read.
            let motion = motion_id
                .and_then(|id| texture_view(resources, id))
                .map_or(scene_view, |(view, _)| view);
            let reactive = reactive_id
                .and_then(|id| texture_view(resources, id))
                .map_or(scene_view, |(view, _)| view);
            let history = previous
                .and_then(|previous| resources.textures.view(previous).ok())
                .unwrap_or(scene_view);
            let frame = TemporalAaParamsGpu {
                texel_size: Vec2::new(1.0 / width.max(1) as f32, 1.0 / height.max(1) as f32),
                ..params
            };
            let Ok(params) = params_buffer(gpu, &frame) else {
                return;
            };
            let Ok(group) = resolve_bind_group(
                gpu,
                &pipeline.layout,
                ResolveViews {
                    scene: scene_view,
                    history,
                    depth: &depth,
                    motion,
                    reactive,
                },
                &params,
            ) else {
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
#[path = "tests/temporal_aa/mod.rs"]
mod tests;
