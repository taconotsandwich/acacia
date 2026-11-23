use std::sync::Once;

use super::*;
use crate::pbr::{PbrPass, PbrVariantKey};
use acacia_render::RenderPassEvent;

/// Warns once that a rendering path without the G-buffer leaves graphs out.
static SHADER_GRAPHS_LEFT_OUT: Once = Once::new();

/// Forward-extended opaque PBR pass. Draws opaque metallic-roughness materials
/// whose shading-extension lobes the G-buffer cannot hold: a specular lobe,
/// or more than one of clearcoat, sheen and anisotropy. Drawn after `AcaciaDeferredLightingFeature`
/// so its output composites over the deferred lighting result in `hdr`; it reads
/// the G-buffer `depth` (loaded, then stored) so its depth-tested, depth-writing
/// draws interleave correctly with the deferred geometry and the later skybox /
/// transparent passes.
///
/// Plain metallic-roughness PBR reaches this pass only on a rendering path
/// without the G-buffer, where it draws `DrawLists::gbuffer` too, testing
/// equal against the depth the depth-normal prepass drew when one did, and
/// its ambient light darkened by the SSAO that prepass fed. Otherwise
/// only materials whose pass mask carries `FORWARD_PBR` are collected into
/// `DrawLists::forward_pbr` for it. Because those lists are separate from
/// `unlit`/`lit`, these draws are also excluded from the GPU-driven bindless
/// batches by construction.
pub struct AcaciaForwardOpaquePbrFeature;

impl AcaciaRenderFeature for AcaciaForwardOpaquePbrFeature {
    fn id(&self) -> &'static str {
        "acacia::forward_opaque_pbr"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Opaques)
    }

    fn order(&self) -> i32 {
        100
    }

    fn name(&self) -> &str {
        "Forward Opaque PBR"
    }

    fn description(&self) -> &str {
        "Forward-extended opaque pass for PBR materials with shading lobes"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            crate::opaque_batches::compact::ensure_gpu_cull_pass(graph, world);
            let target_settings = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default();
            let hdr_format = target_settings.hdr_format;

            let scene = graph.scene_color().to_owned();
            let ssr_attempt = acacia_post::SsrTemporalState::producer_attempt(
                world,
                graph,
                acacia_post::ssr_temporal::SsrProducer::ForwardOpaquePbr,
            );
            graph.add_pass("forward_opaque_pbr", |b| {
                acacia_render3d::depend_on_skinned_deformation(b);
                let batch_buffers = crate::opaque_batches::draw::declare_opaque_batch_reads(b);
                // Without the G-buffer, nothing else draws the plain PBR it holds.
                let draws_gbuffer_list = !b.has_resource("albedo");
                b.write_color(&scene, hdr_format);
                // Read (not write) depth: the G-buffer already produced it and
                // `AcaciaDeferredLightingFeature` still has a read edge on it, so becoming
                // a second graph-level writer would form a 1->2->1 cycle. A read
                // edge still yields a writable depth attachment (LoadOp::Load +
                // StoreOp::Store), so the forward-opaque pipeline's depth_write draws
                // depth-test against the deferred geometry and record their own depth.
                if b.has_resource("albedo") {
                    b.read_depth("depth");
                } else {
                    b.write_depth("depth", target_settings.depth_format);
                }
                // The depth-normal prepass drew every surface of both lists, so
                // the occlusion it fed covers them; on the deferred path the
                // G-buffer holds none of the forward list.
                let lighting = LightingInputs::read_opaque(b, ssr_attempt.clone(), draws_gbuffer_list);
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(pipeline_res) = world.get_resource::<PbrPipelineRes>() else {
                        tracing::warn!("forward_opaque_pbr: PbrPipelineRes missing");
                        return;
                    };
                    let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                        tracing::warn!("forward_opaque_pbr: CameraUniformBuffer missing");
                        return;
                    };
                    let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                        tracing::warn!("forward_opaque_pbr: DrawLists missing");
                        return;
                    };
                    let gbuffer_list: &[_] = if draws_gbuffer_list { &draw_lists.gbuffer } else { &[] };
                    if gbuffer_list.iter().any(|cmd| cmd.pipeline_override.is_some()) {
                        SHADER_GRAPHS_LEFT_OUT.call_once(|| {
                            tracing::warn!(
                                "PBR shader graphs write the G-buffer, so a forward rendering path \
                                 does not draw them; use the deferred path"
                            );
                        });
                    }
                    let has_batches = world.get_resource::<crate::OpaqueBatches>().is_some_and(|batches| {
                        batches.has_bucket(crate::OpaqueBucket::ForwardPbr)
                            || (draws_gbuffer_list && batches.has_bucket(crate::OpaqueBucket::GBuffer))
                    });
                    if draw_lists.forward_pbr.is_empty() && gbuffer_list.is_empty() && !has_batches {
                        if let Some(attempt) = &ssr_attempt {
                            attempt.producer_encoded(acacia_post::ssr_temporal::SsrProducer::ForwardOpaquePbr);
                        }
                        return;
                    }
                    let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                        tracing::warn!("forward_opaque_pbr: camera bind group lookup failed");
                        return;
                    };
                    let cookies_active = world
                        .get_resource::<crate::light_cookies::LightCookies3D>()
                        .is_some_and(|cookies| cookies.is_active());
                    let mut lighting = LightingGroups::new(&lighting);

                    let pass = ctx.pass();
                    // Forward (lit) layout: camera at 0 is constant across the
                    // whole list; each program's lighting (1), the model (2)
                    // and the material (3) vary per draw.
                    pass.set_bind_group(0, camera_bg, &[]);

                    let buckets: &[crate::OpaqueBucket] = if draws_gbuffer_list {
                        &[crate::OpaqueBucket::ForwardPbr, crate::OpaqueBucket::GBuffer]
                    } else {
                        &[crate::OpaqueBucket::ForwardPbr]
                    };
                    let encoded = super::draw_pbr_opaque_buckets(
                        pass,
                        world,
                        res,
                        &pipeline_res,
                        super::PbrBucketPass::new(PbrPass::ForwardOpaque, cookies_active),
                        &mut lighting,
                        batch_buffers,
                        buckets,
                    )
                    .unwrap_or_else(|| {
                        // Opaque draws render order-independently, unlike the transparent pass.
                        let draws = draw_lists
                            .forward_pbr
                            .iter()
                            .map(|cmd| (cmd, MaterialPassMask::FORWARD_PBR))
                            .chain(gbuffer_list.iter().map(|cmd| (cmd, MaterialPassMask::GBUFFER)));
                        draw_pbr(pass, world, res, draws, &mut lighting, |cmd| {
                            let selection = pipeline_res.lookup_for(
                                &cmd.shader,
                                PbrVariantKey {
                                    pass: PbrPass::ForwardOpaque,
                                    crossfade: cmd.crossfade && cmd.instances.is_none(),
                                    double_sided: cmd.double_sided,
                                },
                                cookies_active,
                            )?;
                            if cookies_active
                                && let Some(variant) = selection.lighting
                                && let Some(group) = world.get_resource::<crate::lighting_group::LightingGroup>()
                            {
                                group.log_cookie_budget_drops(res.gpu, true, variant);
                            }
                            Ok(selection)
                        })
                    });
                    if encoded && let Some(attempt) = &ssr_attempt {
                        attempt.producer_encoded(acacia_post::ssr_temporal::SsrProducer::ForwardOpaquePbr);
                    }
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaForwardOpaquePbrFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth("depth".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn warm(
        &self,
        world: &World,
        path: acacia_render::feature::RenderingPath,
    ) -> Result<(), acacia_render::PipelineWarmupError> {
        use crate::warmup::WarmPass;
        crate::warmup::warm_pass(world, WarmPass::Pbr(crate::PbrPass::ForwardOpaque), path)
    }
}
