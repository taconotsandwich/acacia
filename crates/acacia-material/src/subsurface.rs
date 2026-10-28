//! Current-output subsurface diffusion, after deferred lighting and before
//! any forward, sky or transparent contribution.

mod gpu;

use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_ecs::World;
use acacia_post::pipeline_cache::{PostPipelineCell, PostPipelineKey};
use acacia_render::feature::{PipelineSlot, RenderFeature, RenderingPath, RenderingPaths};
use acacia_render::{RenderGraph, RenderTargetSettings};
use acacia_shader::ShaderVariantCache;

use crate::{DiffusionProfileTable, DrawLists, MaterialStore, PbrMaterial};

/// One Burley disc gather and composite for outputs containing subsurface
/// materials. The renderer feature is opt-in; other outputs keep deferred
/// lighting's ordinary one-target pipeline.
pub struct SubsurfaceFeature {
    pipeline: Arc<PostPipelineCell<gpu::Pipeline>>,
}

impl SubsurfaceFeature {
    pub fn new() -> Self {
        Self {
            pipeline: PostPipelineCell::new(),
        }
    }
}

impl Default for SubsurfaceFeature {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Default)]
pub(crate) struct ProfileUsage {
    pub(crate) packed: bool,
    pub(crate) diffuse: bool,
}

pub(crate) fn profile_usage(world: &World) -> ProfileUsage {
    let (Some(draws), Some(materials), Some(profiles)) = (
        world.get_resource::<DrawLists>(),
        world.get_resource::<MaterialStore>(),
        world.get_resource::<DiffusionProfileTable>(),
    ) else {
        return ProfileUsage::default();
    };
    let mut usage = ProfileUsage::default();
    for draw in &draws.gbuffer {
        let Some(material) = materials.get::<PbrMaterial>(draw.material_id) else {
            continue;
        };
        if material.diffusion_profile_slot(Some(&profiles)) == 0 {
            continue;
        }
        // The producer packs a valid profile even when its mask, metal or
        // iris suppresses diffuse scattering, or the feature is absent.
        usage.packed = true;
        let sclera = material.shading_model != crate::ShadingModel::Eye
            || material.clearcoat_texture.is_some();
        usage.diffuse |= material.subsurface_mask > 0.0
            && sclera
            && (material.metallic < 1.0 || material.metallic_roughness_texture.is_some());
    }
    usage
}

pub(crate) fn enabled(graph: &RenderGraph, world: &World) -> bool {
    graph.schedules_feature("acacia::subsurface") && profile_usage(world).diffuse
}

impl RenderFeature for SubsurfaceFeature {
    fn id(&self) -> &'static str {
        "acacia::subsurface"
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
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }
    fn build(&self, graph: &mut RenderGraph, world: &World) {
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
        let defines = if samples > 1 {
            BTreeSet::from(["MULTISAMPLED".to_owned()])
        } else {
            BTreeSet::new()
        };
        let package = world
            .get_resource::<ShaderVariantCache>()
            .and_then(|cache| {
                crate::shader_package::variant(cache.library(), "subsurface", defines).ok()
            });
        let cell = Arc::clone(&self.pipeline);
        graph.add_pass("subsurface", move |builder| {
            if samples > 1 {
                builder.read_multisampled(&source);
                builder.read_multisampled("sss_irradiance");
            } else {
                builder.read(&source);
            }
            builder.read("sss_irradiance");
            builder.read("albedo");
            builder.read("normal");
            builder.read("model");
            builder.read("depth");
            if samples > 1 {
                builder.read_depth("depth");
            }
            builder.write_color_matching("sss_hdr", format, &source);
            builder.publish_scene_color("sss_hdr");
            builder.set_execute_with_world(move |ctx, world, resources| {
                let Some(package) = package.as_ref() else {
                    return;
                };
                let key = PostPipelineKey {
                    supports_f16: resources.gpu.supports_f16(),
                    target_format: format,
                    sample_count: samples,
                };
                let Ok(pipeline) = cell.get_or_try_build(key, || {
                    gpu::Pipeline::build(resources, world, package, format, samples)
                }) else {
                    return;
                };
                let Some(group) = gpu::bind(resources, world, &pipeline.layout, &source, samples)
                else {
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
    }
}

#[cfg(test)]
#[path = "tests/subsurface.rs"]
mod tests;
