//! Depth of field from the lens of the 3D camera being rendered.
//!
//! [`AcaciaDepthOfFieldFeature`] blurs what lies off the plane a camera's lens
//! focuses on, for the cameras that enable `acacia::depth_of_field` through
//! [`acacia_render::CameraRenderOverrides`] or an active [`crate::DepthOfFieldOverride`]
//! zone, by as much as a thin lens of the camera's focal length, aperture and
//! focus distance would. It adds three passes:
//!
//! 1. `dof_setup` halves the scene colour into `dof_half`, with each texel's
//!    circle of confusion in alpha.
//! 2. `dof_gather` spreads each texel of `dof_half` over the shape of the
//!    lens's aperture, as wide as its circle of confusion, into `dof_blur`.
//!    A lens of three or more blades gives the shape as many straight
//!    sides; one of fewer gives a round one.
//! 3. `dof_composite` blends `dof_blur` over the scene colour where it is out
//!    of focus. It draws into the scene colour in place, so what the passes
//!    after it draw there stays sharp.

pub(crate) mod gpu;

use acacia_core::{SettingBlock, SettingSchema, SettingValue};
use acacia_render::config::FeatureSettingError;
use acacia_render::config::settings::{f32_field, setting_f32};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::{GpuDevice, GpuError, api::ShaderArtifactPackage};
use acacia_render::RenderPassEvent;
use acacia_render::camera::CurrentRenderCamera;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot, RenderingPath};
use acacia_render::{RenderResources, RenderTargetSettings, ResourceSizing, VirtualResourceId, engine::RhiRenderGraph};
use acacia_render3d::Camera3D;
use acacia_rhi::TextureFormat;

use crate::fullscreen::linear_sampler;
use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};
use crate::uniforms::DepthOfFieldParamsGpu;
use gpu::{CompositePipeline, HalfPipelines, bind_group, depth_view, params_buffer, texture_view};

/// The half-resolution scene colour, with each texel's circle of confusion.
const HALF: &str = "dof_half";
/// The gathered half-resolution colour, with each texel's blur.
const BLUR: &str = "dof_blur";
const DEPTH: &str = "depth";
const HALF_FORMAT: TextureFormat = TextureFormat::Rgba16Float;

/// The nearest a lens is taken to focus past its focal length, in metres, so
/// a focus distance at or inside the focal length blurs by a finite amount.
const MIN_FOCUS_GAP: f32 = 1e-4;

/// Runtime settings for [`AcaciaDepthOfFieldFeature`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DepthOfFieldConfig {
    /// The largest circle of confusion radius drawn, as a fraction of the
    /// view height. A lens that would blur more is held to this.
    pub max_blur_radius: f32,
}

impl Default for DepthOfFieldConfig {
    fn default() -> Self {
        Self { max_blur_radius: 0.015 }
    }
}

/// Blurs the view of each perspective 3D camera whose effects name depth of
/// field by its lens, and leaves the views of the other cameras untouched.
pub struct AcaciaDepthOfFieldFeature {
    config: DepthOfFieldConfig,
    /// The setup and gather pipelines, which draw into half-resolution
    /// targets of a fixed format.
    half: Arc<PostPipelineCell<HalfPipelines>>,
    /// The composite pipeline, keyed on the format and sample count of the
    /// scene colour it draws into.
    composite: Arc<PostPipelineCell<CompositePipeline>>,
}

impl AcaciaDepthOfFieldFeature {
    pub fn new() -> Self {
        Self::with_config(DepthOfFieldConfig::default())
    }

    pub fn with_config(config: DepthOfFieldConfig) -> Self {
        Self {
            config,
            half: PostPipelineCell::new(),
            composite: PostPipelineCell::new(),
        }
    }

    pub fn config(&self) -> DepthOfFieldConfig {
        self.config
    }
}

impl Default for AcaciaDepthOfFieldFeature {
    fn default() -> Self {
        Self::new()
    }
}

/// The thin lens `camera` blurs its view with, or `None` when the camera is
/// orthographic, its lens has no aperture or sensor, or `max_blur_radius`
/// allows no blur.
pub(crate) fn lens_params(camera: &Camera3D, max_blur_radius: f32) -> Option<DepthOfFieldParamsGpu> {
    let lens = camera.lens();
    let positive = |value: f32| value.is_finite() && value > 0.0;
    if !positive(lens.aperture) || !positive(lens.sensor_height) || !positive(max_blur_radius) {
        return None;
    }
    // A point at distance z images as a disc whose diameter on the sensor is
    // A f |z - S| / (z (S - f)), for a focal length f, an aperture diameter
    // A = f / N and a focus distance S. Halved and over the sensor height,
    // that is the radius as a fraction of the view height.
    let focal_length = camera.focal_length()? / 1000.0;
    let diameter = focal_length / lens.aperture;
    let focus_distance = lens.focus_distance.max(focal_length + MIN_FOCUS_GAP);
    let coc_scale = 0.5 * diameter * focal_length / (focus_distance - focal_length) / (lens.sensor_height / 1000.0);
    coc_scale.is_finite().then_some(DepthOfFieldParamsGpu {
        coc_scale,
        focus_distance,
        max_radius: max_blur_radius,
        near: camera.lens().near_clip,
        far: camera.lens().far_clip,
        blade_count: aperture_sides(lens.blade_count),
        blade_angle: gather_corner_angle(lens.blade_rotation),
        _padding: 0.0,
    })
}

/// The sides of the aperture `blade_count` blades shape, or 0 for a round
/// one when there are too few blades to close a polygon.
fn aperture_sides(blade_count: u32) -> u32 {
    if blade_count >= 3 { blade_count } else { 0 }
}

/// The angle, in radians in the texture the gather reads (whose y runs
/// down), at which it reaches a corner of its shape. A highlight spreads
/// into the aperture's shape, so the gather that collects it takes that
/// shape turned half a turn: a highlight's corner points straight up at a
/// blade rotation of 0 and turns anticlockwise by `blade_rotation` degrees,
/// and the gather's points down and turns the same way. A rotation that is
/// not finite counts as 0.
fn gather_corner_angle(blade_rotation: f32) -> f32 {
    let rotation = if blade_rotation.is_finite() {
        blade_rotation.to_radians()
    } else {
        0.0
    };
    (FRAC_PI_2 - rotation).rem_euclid(TAU)
}

/// The lens of the camera being rendered, when it is a 3D camera that draws
/// depth of field.
pub(crate) fn current_lens_params(world: &World, max_blur_radius: f32) -> Option<DepthOfFieldParamsGpu> {
    let entity = world.get_resource::<CurrentRenderCamera>()?.entity?;
    if !crate::camera_effect_availability::available_in_view(world) {
        return None;
    }
    let camera = world.get_component::<Camera3D>(entity)?;
    let overrides = acacia_render::engine::current_camera_render_overrides(world);
    let camera_enabled = overrides
        .as_ref()
        .and_then(|o| o.feature_enabled("acacia::depth_of_field"))
        .unwrap_or(false);
    let mut base = DepthOfFieldConfig { max_blur_radius };
    if let Some(SettingValue::Float(radius)) = overrides
        .as_ref()
        .and_then(|o| o.feature_setting("acacia::depth_of_field", "max_blur_radius"))
        && radius.is_finite()
        && (0.0..=0.1).contains(radius)
    {
        base.max_blur_radius = *radius;
    }
    let settings =
        crate::zone::in_view(world, crate::DepthOfFieldOverride::from_base(camera_enabled, base)).applied_to(base)?;
    lens_params(&camera, settings.max_blur_radius)
}

impl AcaciaRenderFeature for AcaciaDepthOfFieldFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::depth_of_field"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterTransparents)
    }

    fn order(&self) -> i32 {
        0
    }

    fn name(&self) -> &str {
        "Depth of Field"
    }

    fn description(&self) -> &str {
        "Blurs what lies off the plane a camera's lens focuses on"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let Some(params) = current_lens_params(world, self.config.max_blur_radius) else {
                return;
            };
            let scene = graph.scene_color().to_owned();
            if !graph.has_resource(&scene) || !graph.has_resource(DEPTH) {
                return;
            }
            let package = crate::shader_package::fixed(world, "depth_of_field").map(Arc::new);
            let hdr_format = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default()
                .hdr_format;

            add_half_pass(
                graph,
                "dof_setup",
                HalfPass::Setup,
                &scene,
                params,
                Arc::clone(&self.half),
                package.clone(),
            );
            add_half_pass(
                graph,
                "dof_gather",
                HalfPass::Gather,
                HALF,
                params,
                Arc::clone(&self.half),
                package.clone(),
            );
            add_composite_pass(graph, scene, hdr_format, params, Arc::clone(&self.composite), package);
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaDepthOfFieldFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth(DEPTH.into())]
    }

    fn warm(&self, world: &World, _path: RenderingPath) -> Result<(), acacia_render::PipelineWarmupError> {
        if current_lens_params(world, self.config.max_blur_radius).is_none() {
            return Ok(());
        }
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return Ok(());
        };
        let settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let package = crate::shader_package::fixed(world, "depth_of_field").ok_or(
            acacia_render::PipelineWarmupError::MissingResource("baked depth-of-field shader package is missing"),
        )?;
        let target = world
            .get_resource::<acacia_render::CurrentPipelineWarmTarget>()
            .map(|target| target.clone())
            .unwrap_or(acacia_render::CurrentPipelineWarmTarget {
                format: settings.hdr_format,
                sample_count: settings.sample_count(),
                passes: Vec::new(),
            });
        half_pipelines(&self.half, &gpu, &package)?;
        composite_pipeline(&self.composite, &gpu, &package, target.format, target.sample_count)?;
        Ok(())
    }

    fn draws_in_output(&self, world: &World) -> bool {
        crate::camera_effect_availability::available_in_view(world)
    }

    fn settings_schema(&self) -> SettingSchema {
        SettingSchema::new(
            self.id().to_owned(),
            vec![f32_field("max_blur_radius", 0.015, Some(0.0), Some(0.1))],
        )
        .expect("depth of field settings schema")
    }

    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        self.config = DepthOfFieldConfig {
            max_blur_radius: setting_f32(settings, "max_blur_radius")?,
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

#[derive(Clone, Copy)]
enum HalfPass {
    Setup,
    Gather,
}

/// The baked shader package the passes draw with, which a world without a
/// shader library lacks.
type Package = Option<Arc<ShaderArtifactPackage>>;

/// Add the pass that draws `input` into a half-resolution target: `dof_half`
/// for the setup, `dof_blur` for the gather.
fn add_half_pass(
    graph: &mut RhiRenderGraph,
    label: &'static str,
    kind: HalfPass,
    input: &str,
    params: DepthOfFieldParamsGpu,
    cell: Arc<PostPipelineCell<HalfPipelines>>,
    package: Package,
) {
    let input = input.to_owned();
    graph.add_pass(label, move |builder| {
        let input_id = builder.read(&input);
        let depth_id = builder.read(DEPTH);
        match kind {
            HalfPass::Setup => {
                builder.write_color_sized(
                    HALF,
                    HALF_FORMAT,
                    ResourceSizing::Matching {
                        resource: input_id,
                        scale: 0.5,
                    },
                );
            }
            HalfPass::Gather => {
                builder.write_color_matching(BLUR, HALF_FORMAT, HALF);
            }
        }
        builder.set_execute(move |context, resources| {
            let Some(package) = package.as_deref() else {
                tracing::warn!("{label}: baked shader package is missing");
                return;
            };
            let gpu = resources.gpu;
            let Ok(pipelines) = half_pipelines(&cell, gpu, package) else {
                return;
            };
            let Some(group) = pass_bind_group(resources, label, &pipelines.layout, input_id, depth_id, params) else {
                return;
            };
            let pass = context.pass();
            pass.set_pipeline(match kind {
                HalfPass::Setup => &pipelines.setup,
                HalfPass::Gather => &pipelines.gather,
            });
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        });
    });
}

/// Add the pass that blends `dof_blur` over `scene` in place, at the format
/// and sample count of the scene colour's attachment.
fn add_composite_pass(
    graph: &mut RhiRenderGraph,
    scene: String,
    hdr_format: TextureFormat,
    params: DepthOfFieldParamsGpu,
    cell: Arc<PostPipelineCell<CompositePipeline>>,
    package: Package,
) {
    graph.add_pass("dof_composite", move |builder| {
        let blur_id = builder.read(BLUR);
        let depth_id = builder.read(DEPTH);
        let target_id = builder.write_color(&scene, hdr_format);
        builder.set_execute(move |context, resources| {
            let Some(package) = package.as_deref() else {
                tracing::warn!("dof_composite: baked shader package is missing");
                return;
            };
            let Some(target) = resources.allocations.attachment_handle(target_id) else {
                tracing::warn!("dof_composite: {scene} attachment missing");
                return;
            };
            let (Ok(format), Ok(sample_count)) = (
                resources.textures.format(target),
                resources.textures.sample_count(target),
            ) else {
                return;
            };
            let gpu = resources.gpu;
            let Ok(pipeline) = composite_pipeline(&cell, gpu, package, format, sample_count) else {
                return;
            };
            let Some(group) = pass_bind_group(resources, "dof_composite", &pipeline.layout, blur_id, depth_id, params)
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

/// The bind group a pass draws `input` with: the colour, the view's depth,
/// a linear sampler and the lens.
fn pass_bind_group(
    resources: &RenderResources<'_>,
    label: &'static str,
    layout: &acacia_gpu::api::BindGroupLayout,
    input: VirtualResourceId,
    depth: VirtualResourceId,
    params: DepthOfFieldParamsGpu,
) -> Option<acacia_gpu::api::BindGroup> {
    let Some(color_view) = texture_view(resources, input) else {
        tracing::warn!("{label}: color texture missing");
        return None;
    };
    let Some(depth) = depth_view(resources, depth) else {
        tracing::warn!("{label}: {DEPTH} texture missing");
        return None;
    };
    let gpu = resources.gpu;
    let sampler = linear_sampler(gpu, "depth_of_field").ok()?;
    let params = params_buffer(gpu, &params).ok()?;
    bind_group(gpu, label, layout, color_view, &depth, &sampler, &params).ok()
}

fn half_pipelines(
    cell: &PostPipelineCell<HalfPipelines>,
    gpu: &GpuDevice,
    package: &ShaderArtifactPackage,
) -> Result<Arc<HalfPipelines>, GpuError> {
    cell.get_or_try_build(PostPipelineKey::variant_only(gpu.supports_f16(), gpu.id()), || {
        HalfPipelines::build(gpu, package, HALF_FORMAT)
    })
}

fn composite_pipeline(
    cell: &PostPipelineCell<CompositePipeline>,
    gpu: &GpuDevice,
    package: &ShaderArtifactPackage,
    format: TextureFormat,
    sample_count: u32,
) -> Result<Arc<CompositePipeline>, GpuError> {
    cell.get_or_try_build(
        PostPipelineKey {
            device: gpu.id(),
            supports_f16: gpu.supports_f16(),
            target_format: format,
            sample_count,
        },
        || CompositePipeline::build(gpu, package, format, sample_count),
    )
}

#[cfg(test)]
#[path = "tests/dof/mod.rs"]
mod tests;
