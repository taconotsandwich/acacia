use super::*;
use crate::pbr::{PbrPass, PbrVariantKey};
use acacia_render::RenderPassEvent;

/// Forward transmissive PBR pass (KHR_materials_transmission / _volume /
/// _ior). Draws opaque PBR materials whose transmission lobe is active, after
/// the `scene_color_copy` pass has snapshotted the opaque scene, so their
/// fragment shader (`fs_transmissive`) can sample what lies behind the glass.
///
/// Transmission is NOT alpha blending: these draws keep opaque depth
/// semantics (depth-test + depth-write on, no blend state) and are collected
/// into their own `DrawLists::transmissive` list, never the transparent one.
/// Ordering is edge-driven: the `scene_color_ready` buffer read places this
/// pass after the snapshot, and the `hdr` write appends it to the writer
/// chain after the skybox (the snapshot's source), before the transparent
/// pass.
pub struct AcaciaForwardTransmissiveFeature;

impl AcaciaRenderFeature for AcaciaForwardTransmissiveFeature {
    fn id(&self) -> &'static str {
        "acacia::forward_transmissive"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Transparents)
    }

    fn order(&self) -> i32 {
        100
    }

    fn name(&self) -> &str {
        "Forward Transmissive"
    }

    fn description(&self) -> &str {
        "Forward pass for transmissive PBR materials sampling the scene-color snapshot"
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
            graph.add_pass("forward_transmissive", |b| {
                acacia_render3d::depend_on_skinned_deformation(b);
                let batch_buffers = crate::opaque_batches::draw::declare_opaque_batch_reads(b);
                b.write_color(&scene, hdr_format);
                // Same read-not-write depth reasoning as forward_opaque_pbr: the
                // read edge yields a writable depth attachment (LoadOp::Load +
                // StoreOp::Store) without forming a second-writer cycle, so the
                // transmissive pipeline's depth_write draws test against all
                // opaque geometry and record their own depth for later passes.
                b.read_depth("depth");
                // Ordering token from scene_color_copy: guarantees the snapshot
                // of the pre-transmissive hdr is complete before this pass
                // overwrites hdr.
                b.read_buffer(SCENE_COLOR_READY);
                let lighting = LightingInputs::read(b);
                let media_inputs = crate::vertex_media::VertexMedia::read(b);
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(pipeline_res) = world.get_resource::<PbrPipelineRes>() else {
                        tracing::warn!("forward_transmissive: PbrPipelineRes missing");
                        return;
                    };
                    let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                        tracing::warn!("forward_transmissive: CameraUniformBuffer missing");
                        return;
                    };
                    let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                        tracing::warn!("forward_transmissive: DrawLists missing");
                        return;
                    };
                    let has_batches = world
                        .get_resource::<crate::OpaqueBatches>()
                        .is_some_and(|batches| batches.has_bucket(crate::OpaqueBucket::ForwardTransmissive));
                    if draw_lists.transmissive.is_empty() && !has_batches {
                        return;
                    }
                    let Some(scene_color) = world.get_resource::<SceneColorTarget>() else {
                        tracing::warn!("forward_transmissive: SceneColorTarget missing");
                        return;
                    };
                    let Ok(media_views) = camera_ub.media.views(&media_inputs, res) else {
                        tracing::warn!("forward_transmissive: camera buffer lookup failed");
                        return;
                    };
                    let Ok(camera_bg) = scene_color.fragment_bind_group(
                        res.gpu,
                        &pipeline_res.scene_color_bg_layout,
                        &camera_ub,
                        res.buffers,
                        Some(&media_views),
                    ) else {
                        tracing::warn!("forward_transmissive: camera bind group creation failed");
                        return;
                    };
                    let cookies_active = world
                        .get_resource::<crate::light_cookies::LightCookies3D>()
                        .is_some_and(|cookies| cookies.is_active());
                    let mut lighting = LightingGroups::new(&lighting);

                    let pass = ctx.pass();
                    pass.set_bind_group(0, &camera_bg, &[]);

                    // Opaque depth semantics render order-independently.
                    let used_batches = super::draw_pbr_opaque_buckets(
                        pass,
                        world,
                        res,
                        &pipeline_res,
                        super::PbrBucketPass::new(PbrPass::ForwardTransmissive, cookies_active),
                        &mut lighting,
                        batch_buffers,
                        &[crate::OpaqueBucket::ForwardTransmissive],
                    )
                    .is_some();
                    if !used_batches {
                        let draws = draw_lists
                            .transmissive
                            .iter()
                            .map(|cmd| (cmd, MaterialPassMask::FORWARD_TRANSMISSIVE));
                        draw_pbr(pass, world, res, draws, &mut lighting, |cmd| {
                            let selection = pipeline_res.lookup_for(
                                &cmd.shader,
                                PbrVariantKey {
                                    pass: PbrPass::ForwardTransmissive,
                                    crossfade: cmd.crossfade && cmd.instances.is_none(),
                                    double_sided: cmd.double_sided,
                                },
                                cookies_active,
                            )?;
                            if cookies_active
                                && let Some(variant) = selection.lighting
                                && let Some(group) = world.get_resource::<crate::lighting_group::LightingGroup>()
                            {
                                group.log_cookie_budget_drops(res.gpu, false, variant);
                            }
                            Ok(selection)
                        });
                    }
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaForwardTransmissiveFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Depth("depth".into()),
            PipelineSlot::Buffer(SCENE_COLOR_READY.into()),
        ]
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
        crate::warmup::warm_pass(world, WarmPass::Pbr(crate::PbrPass::ForwardTransmissive), path)
    }
}
