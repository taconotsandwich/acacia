use super::*;
use crate::pbr::{PbrPass, PbrVariantKey};
use acacia_render::RenderPassEvent;

/// Deferred geometry pass writing albedo, normals, and metallic/roughness to
/// the gbuffer for later lighting.
pub struct AcaciaGBufferFeature;

impl AcaciaRenderFeature for AcaciaGBufferFeature {
    fn id(&self) -> &'static str {
        "acacia::gbuffer"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::GBuffer)
    }

    fn order(&self) -> i32 {
        0
    }

    // The deferred path shades what this pass writes, and needs it.
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn name(&self) -> &str {
        "GBuffer"
    }

    fn description(&self) -> &str {
        "Deferred geometry pass writing albedo, normals, and metallic/roughness"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            crate::opaque_batches::compact::ensure_gpu_cull_pass(graph, world);
            let depth_format = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default()
                .depth_format;

            let packed = crate::subsurface::profile_usage(world).packed;
            let ssr_attempt = acacia_post::SsrTemporalState::producer_attempt(
                world,
                graph,
                acacia_post::ssr_temporal::SsrProducer::GBuffer,
            );
            graph.add_pass("gbuffer", |b| {
                acacia_render3d::depend_on_skinned_deformation(b);
                let batch_buffers = crate::opaque_batches::draw::declare_opaque_batch_reads(b);
                declare_gbuffer_attachments(b, depth_format);
                b.set_packed_color("normal", "depth", acacia_render::resource::PackedColorKind::Normal);
                b.set_packed_color(
                    "metallic_roughness",
                    "depth",
                    acacia_render::resource::PackedColorKind::MetallicRoughness,
                );
                b.set_packed_color("albedo", "depth", acacia_render::resource::PackedColorKind::Albedo);
                if packed {
                    b.set_packed_alpha("emissive", "model", "depth");
                }
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(pipeline_res) = world.get_resource::<PbrPipelineRes>() else {
                        tracing::warn!("gbuffer: PbrPipelineRes missing");
                        return;
                    };
                    let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                        tracing::warn!("gbuffer: CameraUniformBuffer missing");
                        return;
                    };
                    let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                        tracing::warn!("gbuffer: DrawLists missing");
                        return;
                    };
                    let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                        tracing::warn!("gbuffer: camera bind group lookup failed");
                        return;
                    };

                    let has_batches = world
                        .get_resource::<crate::OpaqueBatches>()
                        .is_some_and(|batches| batches.has_bucket(crate::OpaqueBucket::GBuffer));
                    if draw_lists.gbuffer.is_empty() && !has_batches {
                        if let Some(attempt) = &ssr_attempt {
                            attempt.producer_encoded(acacia_post::ssr_temporal::SsrProducer::GBuffer);
                        }
                        return;
                    }

                    let pass = ctx.pass();
                    pass.set_bind_group(0, camera_bg, &[]);
                    pass.set_bind_group(1, &pipeline_res.empty_bg, &[]);

                    let encoded = super::draw_pbr_opaque_buckets(
                        pass,
                        world,
                        res,
                        &pipeline_res,
                        super::PbrBucketPass::without_cookies(PbrPass::GBuffer),
                        batch_buffers,
                        &[crate::OpaqueBucket::GBuffer],
                    )
                    .unwrap_or_else(|| {
                        let draws = draw_lists.gbuffer.iter().map(|cmd| (cmd, MaterialPassMask::GBUFFER));
                        draw_pbr(pass, world, res, draws, |cmd| {
                            pipeline_res.lookup(PbrVariantKey {
                                pass: PbrPass::GBuffer,
                                crossfade: cmd.crossfade && cmd.instances.is_none(),
                                double_sided: cmd.double_sided,
                            })
                        })
                    });
                    if encoded && let Some(attempt) = &ssr_attempt {
                        attempt.producer_encoded(acacia_post::ssr_temporal::SsrProducer::GBuffer);
                    }
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaGBufferFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("albedo".into()),
            PipelineSlot::Color("normal".into()),
            PipelineSlot::Color("metallic_roughness".into()),
            PipelineSlot::Color("emissive".into()),
            PipelineSlot::Color("model".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }

    fn warm(
        &self,
        world: &World,
        path: acacia_render::feature::RenderingPath,
    ) -> Result<(), acacia_render::PipelineWarmupError> {
        use crate::warmup::WarmPass;
        crate::warmup::warm_pass(world, WarmPass::Pbr(crate::PbrPass::GBuffer), path)
    }

    fn required_by(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }
}

pub(super) fn declare_gbuffer_attachments(
    b: &mut acacia_render::builder::PassBuilder<'_>,
    depth_format: acacia_rhi::TextureFormat,
) {
    b.write_color("albedo", acacia_rhi::TextureFormat::Rgba16Uint);
    b.write_color("normal", acacia_rhi::TextureFormat::Rgba16Uint);
    b.write_color("metallic_roughness", acacia_rhi::TextureFormat::Rg16Uint);
    b.write_color("emissive", acacia_rhi::TextureFormat::Rgba16Float);
    b.write_color("model", acacia_rhi::TextureFormat::Rgba8Uint);
    b.write_depth("depth", depth_format);
}
