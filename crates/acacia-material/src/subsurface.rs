//! Current-output subsurface diffusion, after deferred lighting and before
//! any forward, sky or transparent contribution.

mod gpu;

use acacia_core::Vector3;
use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::api::BindGroupLayout;
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, GpuError, api::ShaderArtifactPackage};
use acacia_post::pipeline_cache::{PostPipelineCell, PostPipelineKey};
use acacia_render::RenderPassEvent;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot, RenderingPath, RenderingPaths};
use acacia_render::{CurrentPipelineWarmTarget, RenderTargetSettings, engine::RhiRenderGraph};
use acacia_shader::ShaderVariantCache;

use crate::{DiffusionProfileTable, DrawLists, MaterialStore, PbrMaterial};

/// One Burley disc gather and composite for outputs containing subsurface
/// materials. The renderer feature is opt-in; other outputs keep deferred
/// lighting's ordinary one-target pipeline.
pub struct AcaciaSubsurfaceFeature {
    pipeline: Arc<PostPipelineCell<gpu::Pipeline>>,
}

impl AcaciaSubsurfaceFeature {
    pub fn new() -> Self {
        Self {
            pipeline: PostPipelineCell::new(),
        }
    }
}

impl Default for AcaciaSubsurfaceFeature {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Default)]
pub(crate) struct ProfileUsage {
    pub(crate) packed: bool,
    pub(crate) diffuse: bool,
}

fn draw_survives_gpu_cull(
    draw: &crate::DrawCommand,
    table: &acacia_render3d::InstanceTable,
    frustum: &acacia_core::Frustum,
    culling_mask: u32,
) -> bool {
    let (first, count) = match draw.instances {
        Some(range) => (range.first as usize, range.count as usize),
        None => (draw.slot as usize, 1usize),
    };
    let Some(end) = first.checked_add(count) else {
        return false;
    };
    let Some(records) = table.records().get(first..end) else {
        return false;
    };
    records.iter().any(|inst| {
        (inst.layer_mask & culling_mask) != 0
            && (inst.bounds_radius <= 0.0
                || frustum.contains_sphere(Vector3::from_array(inst.bounds_center), inst.bounds_radius))
    })
}

pub(crate) fn profile_usage(world: &World) -> ProfileUsage {
    let (Some(draws), Some(materials), Some(profiles)) = (
        world.get_resource::<DrawLists>(),
        world.get_resource::<MaterialStore>(),
        world.get_resource::<DiffusionProfileTable>(),
    ) else {
        return ProfileUsage::default();
    };
    let gpu_cull = world
        .get_resource::<crate::opaque_batches::OpaqueBatches>()
        .and_then(|batches| match batches.cull_mode() {
            crate::opaque_batches::CompactCullMode::VisibilityBitset => None,
            crate::opaque_batches::CompactCullMode::FrustumAndLayer {
                frustum_planes,
                culling_mask,
            } => Some((
                crate::opaque_batches::builder::frustum_from_planes(&frustum_planes),
                culling_mask,
            )),
        });
    let table = gpu_cull.and_then(|_| world.get_resource::<acacia_render3d::InstanceTable>());
    let mut usage = ProfileUsage::default();
    for draw in &draws.gbuffer {
        let Some(material) = materials.get::<PbrMaterial>(draw.material_id) else {
            continue;
        };
        if material.diffusion_profile_slot(Some(&profiles)) == 0 {
            continue;
        }
        if let (Some((frustum, culling_mask)), Some(table)) = (&gpu_cull, table.as_deref())
            && !draw_survives_gpu_cull(draw, table, frustum, *culling_mask)
        {
            continue;
        }
        // The producer packs a valid profile even when its mask, metal or
        // iris suppresses diffuse scattering, or the feature is absent.
        usage.packed = true;
        let sclera = material.shading_model != crate::ShadingModel::Eye || material.clearcoat_texture.is_some();
        usage.diffuse |= material.subsurface_mask > 0.0
            && sclera
            && (material.metallic < 1.0 || material.metallic_roughness_texture.is_some());
    }
    usage
}

pub(crate) fn enabled(graph: &RhiRenderGraph, world: &World) -> bool {
    graph.schedules_feature("acacia::subsurface") && profile_usage(world).diffuse
}

impl AcaciaRenderFeature for AcaciaSubsurfaceFeature {
    fn id(&self) -> &'static str {
        "acacia::subsurface"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::DeferredLights)
    }

    fn order(&self) -> i32 {
        100
    }
    fn name(&self) -> &str {
        "Subsurface Scattering"
    }
    fn description(&self) -> &str {
        "Burley diffusion of opaque subsurface irradiance"
    }
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            if !enabled(graph, world) {
                return;
            }
            let ssr_attempt = acacia_post::SsrTemporalState::producer_attempt(
                world,
                graph,
                acacia_post::ssr_temporal::SsrProducer::Subsurface,
            );
            if !graph.has_resource("sss_irradiance") {
                return;
            }
            let source = graph.scene_color().to_owned();
            let samples = graph.sample_count();
            let format = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default()
                .hdr_format;
            let package = shader_package(world, samples).ok();
            let cell = Arc::clone(&self.pipeline);
            graph.add_pass("subsurface", move |builder| {
                let sharp = if samples > 1 {
                    builder.read_multisampled(&source)
                } else {
                    builder.read(&source)
                };
                if samples > 1 {
                    builder.read_multisampled("sss_irradiance");
                }
                let irradiance = builder.read("sss_irradiance");
                let albedo = builder.read("albedo");
                let normal = builder.read("normal");
                let model = builder.read("model");
                let depth = builder.read("depth");
                if samples > 1 {
                    builder.read_depth("depth");
                }
                builder.write_color_matching("sss_hdr", format, &source);
                builder.publish_scene_color("sss_hdr");
                let inputs = gpu::Inputs {
                    sharp,
                    irradiance,
                    albedo,
                    normal,
                    model,
                    depth,
                };
                builder.set_execute_with_world(move |ctx, world, resources| {
                    let Some(package) = package.as_ref() else {
                        return;
                    };
                    let Some(deferred) = world.get_resource::<crate::DeferredLightingPipelineRes>() else {
                        return;
                    };
                    let Ok(camera_layout) = resources.bind_groups.get_layout(deferred.layouts.camera_bg_layout) else {
                        return;
                    };
                    let target = gpu::Target {
                        format,
                        samples,
                        depth_format: (samples > 1).then_some(deferred.target.depth_format),
                    };
                    let Ok(pipeline) = subsurface_pipeline(&cell, resources.gpu, camera_layout, package, target) else {
                        return;
                    };
                    let Some(group) = gpu::bind(resources, world, &pipeline.layout, inputs, samples) else {
                        return;
                    };
                    let Some(camera) = world.get_resource::<crate::CameraUniformBuffer>() else {
                        return;
                    };
                    let Ok(camera_group) = resources.bind_groups.get_group(camera.bind_group) else {
                        return;
                    };
                    let pass = ctx.pass();
                    pass.set_pipeline(&pipeline.pipeline);
                    pass.set_bind_group(0, camera_group, &[]);
                    pass.set_bind_group(1, &group, &[]);
                    pass.draw(0..3, 0..1);
                    if let Some(attempt) = &ssr_attempt {
                        attempt.producer_encoded(acacia_post::ssr_temporal::SsrProducer::Subsurface);
                    }
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaSubsurfaceFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth("depth".into())]
    }
    fn warm(&self, world: &World, path: RenderingPath) -> Result<(), acacia_render::PipelineWarmupError> {
        if path != RenderingPath::Deferred
            || !self.is_active()
            || !self.draws_in_output(world)
            || !profile_usage(world).diffuse
        {
            return Ok(());
        }
        let plan = world.get_resource::<CurrentPipelineWarmTarget>();
        let pass = plan.as_ref().and_then(|plan| plan.pass("subsurface"));
        if plan.is_some() && pass.is_none() {
            return Ok(());
        }
        let (Some(gpu), Some(groups), Some(buffers), Some(profiles), Some(camera), Some(deferred)) = (
            world.get_resource::<GpuDevice>(),
            world.get_resource::<BindGroupStore>(),
            world.get_resource::<BufferStore>(),
            world.get_resource::<crate::diffusion_profile::DiffusionProfileGpu>(),
            world.get_resource::<crate::CameraUniformBuffer>(),
            world.get_resource::<crate::DeferredLightingPipelineRes>(),
        ) else {
            return Ok(());
        };
        if buffers.get(profiles.buffer).is_err() || groups.get_group(camera.bind_group).is_err() {
            return Ok(());
        }
        let settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let target = match pass {
            Some(pass) => {
                let (format, samples) = pass
                    .colors
                    .first()
                    .copied()
                    .unwrap_or((settings.hdr_format, settings.sample_count()));
                gpu::Target {
                    format,
                    samples,
                    depth_format: pass.depth.map(|(format, _)| format),
                }
            }
            None => gpu::Target {
                format: settings.hdr_format,
                samples: settings.sample_count(),
                depth_format: (settings.sample_count() > 1).then_some(deferred.target.depth_format),
            },
        };
        let package = shader_package(world, target.samples)?;
        let camera_layout = groups.get_layout(deferred.layouts.camera_bg_layout)?;
        subsurface_pipeline(&self.pipeline, &gpu, camera_layout, &package, target)?;
        Ok(())
    }
}

fn shader_package(world: &World, samples: u32) -> Result<ShaderArtifactPackage, acacia_render::PipelineWarmupError> {
    let defines = if samples > 1 {
        BTreeSet::from(["MULTISAMPLED".to_owned()])
    } else {
        BTreeSet::new()
    };
    let cache =
        world
            .get_resource::<ShaderVariantCache>()
            .ok_or(acacia_render::PipelineWarmupError::MissingResource(
                "baked subsurface shader library is missing",
            ))?;
    Ok(crate::shader_package::variant(cache.library(), "subsurface", defines)?)
}

fn subsurface_pipeline(
    cell: &PostPipelineCell<gpu::Pipeline>,
    gpu: &GpuDevice,
    camera_layout: &BindGroupLayout,
    package: &ShaderArtifactPackage,
    target: gpu::Target,
) -> Result<Arc<gpu::Pipeline>, GpuError> {
    cell.get_or_try_build(
        PostPipelineKey {
            device: gpu.id(),
            supports_f16: gpu.supports_f16(),
            target_format: target.format,
            sample_count: target.samples,
        },
        || gpu::Pipeline::build(gpu, camera_layout, package, target),
    )
}

#[cfg(test)]
#[path = "tests/subsurface.rs"]
mod tests;
