use super::*;
use crate::pbr::{PbrPass, PbrVariantKey};
use acacia_render::RenderPassEvent;

/// The depth, normals and metallic-roughness of the opaque PBR geometry, laid
/// out as the G-buffer lays them out, for the screen-space effects of the
/// forward paths that read them: the depth copy, SSAO and SSR. The deferred
/// path's G-buffer holds them already, so it draws on the forward paths
/// alone, and there only while one of those effects draws.
///
/// The forward-opaque pass draws the same geometry after it and tests equal
/// against the depth it wrote, which `@invariant` positions keep exact.
pub(crate) struct AcaciaDepthNormalPrepassFeature;

impl AcaciaRenderFeature for AcaciaDepthNormalPrepassFeature {
    fn id(&self) -> &'static str {
        "acacia::depth_normal_prepass"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::GBuffer)
    }

    fn order(&self) -> i32 {
        400
    }

    fn name(&self) -> &str {
        "Depth-Normal Prepass"
    }

    fn description(&self) -> &str {
        "Depth, normals and metallic/roughness of opaque PBR geometry for forward screen-space \
         effects"
    }

    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Forward).with(RenderingPath::ForwardPlus)
    }

    fn drawn_on_demand(&self) -> bool {
        true
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            crate::opaque_batches::compact::ensure_gpu_cull_pass(graph, world);
            let depth_format = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default()
                .depth_format;

            let ssr_attempt = acacia_post::SsrTemporalState::producer_attempt(
                world,
                graph,
                acacia_post::ssr_temporal::SsrProducer::DepthNormal,
            );
            graph.add_pass("depth_normal_prepass", |b| {
                acacia_render3d::depend_on_skinned_deformation(b);
                let batch_buffers = crate::opaque_batches::draw::declare_opaque_batch_reads(b);
                b.write_color("normal", acacia_rhi::TextureFormat::Rgba16Uint);
                b.write_color("metallic_roughness", acacia_rhi::TextureFormat::Rg16Uint);
                b.write_depth("depth", depth_format);
                b.set_packed_color("normal", "depth", acacia_render::resource::PackedColorKind::Normal);
                b.set_packed_color(
                    "metallic_roughness",
                    "depth",
                    acacia_render::resource::PackedColorKind::MetallicRoughness,
                );
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(pipeline_res) = world.get_resource::<PbrPipelineRes>() else {
                        tracing::warn!("depth_normal_prepass: PbrPipelineRes missing");
                        return;
                    };
                    let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                        tracing::warn!("depth_normal_prepass: CameraUniformBuffer missing");
                        return;
                    };
                    let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                        tracing::warn!("depth_normal_prepass: DrawLists missing");
                        return;
                    };
                    let has_batches = world.get_resource::<crate::OpaqueBatches>().is_some_and(|batches| {
                        batches.has_bucket(crate::OpaqueBucket::GBuffer)
                            || batches.has_bucket(crate::OpaqueBucket::ForwardPbr)
                    });
                    if draw_lists.gbuffer.is_empty() && draw_lists.forward_pbr.is_empty() && !has_batches {
                        if let Some(attempt) = &ssr_attempt {
                            attempt.producer_encoded(acacia_post::ssr_temporal::SsrProducer::DepthNormal);
                        }
                        return;
                    }
                    let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                        tracing::warn!("depth_normal_prepass: camera bind group lookup failed");
                        return;
                    };

                    let pass = ctx.pass();
                    pass.set_bind_group(0, camera_bg, &[]);
                    pass.set_bind_group(1, &pipeline_res.empty_bg, &[]);
                    let encoded = super::draw_pbr_opaque_buckets(
                        pass,
                        world,
                        res,
                        &pipeline_res,
                        super::PbrBucketPass::without_cookies(PbrPass::DepthNormal),
                        &mut LightingGroups::default(),
                        batch_buffers,
                        &[crate::OpaqueBucket::GBuffer, crate::OpaqueBucket::ForwardPbr],
                    )
                    .unwrap_or_else(|| {
                        // Every opaque PBR draw the forward-opaque pass draws.
                        let draws = draw_lists
                            .gbuffer
                            .iter()
                            .map(|cmd| (cmd, MaterialPassMask::GBUFFER))
                            .chain(
                                draw_lists
                                    .forward_pbr
                                    .iter()
                                    .map(|cmd| (cmd, MaterialPassMask::FORWARD_PBR)),
                            );
                        draw_pbr(pass, world, res, draws, &mut LightingGroups::default(), |cmd| {
                            pipeline_res.lookup(
                                &cmd.shader,
                                PbrVariantKey {
                                    pass: PbrPass::DepthNormal,
                                    crossfade: cmd.crossfade && cmd.instances.is_none(),
                                    double_sided: cmd.double_sided,
                                },
                            )
                        })
                    });
                    if encoded && let Some(attempt) = &ssr_attempt {
                        attempt.producer_encoded(acacia_post::ssr_temporal::SsrProducer::DepthNormal);
                    }
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaDepthNormalPrepassFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("normal".into()),
            PipelineSlot::Color("metallic_roughness".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }

    fn warm(
        &self,
        world: &World,
        path: acacia_render::feature::RenderingPath,
    ) -> Result<(), acacia_render::PipelineWarmupError> {
        use crate::warmup::WarmPass;
        crate::warmup::warm_pass(world, WarmPass::Pbr(crate::PbrPass::DepthNormal), path)
    }
}
