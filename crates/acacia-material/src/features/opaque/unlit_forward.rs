use crate::opaque_batches::draw::{ResolvedPipelines, declare_opaque_batch_reads, try_draw_opaque_buckets};
use crate::opaque_batches::{AlphaVariant, BatchPipelineSpec, OpaqueBucket};

use super::*;

fn resolve_alpha(variant: AlphaVariant) -> AlphaMode {
    match variant {
        AlphaVariant::Opaque => AlphaMode::Opaque,
        AlphaVariant::Cutoff => AlphaMode::Cutoff(0.5),
        AlphaVariant::Blend => AlphaMode::Blend,
    }
}

impl OpaqueUnlitFeature {
    pub(super) fn build_unlit_forward(graph: &mut RenderGraph, world: &World) {
        crate::opaque_batches::compact::ensure_gpu_cull_pass(graph, world);
        let target_settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let hdr_format = target_settings.hdr_format;
        let depth_format = target_settings.depth_format;

        let scene = graph.scene_color().to_owned();
        let ssr_attempt = acacia_post::SsrTemporalState::producer_attempt(
            world,
            graph,
            acacia_post::ssr_temporal::SsrProducer::OpaqueUnlit,
        );
        graph.add_pass("unlit_forward", |b| {
            acacia_render3d::depend_on_skinned_deformation(b);
            b.write_color(&scene, hdr_format);
            // Read depth when deferred GBuffer already wrote it to avoid a 1->2->1 cycle.
            if b.has_resource("depth") {
                b.read_depth("depth");
            } else {
                b.write_depth("depth", depth_format);
            }
            let lighting = LightingInputs::read(b);
            let batch_buffers = declare_opaque_batch_reads(b);
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(pipeline_res) = world.get_resource::<UnlitPipelineRes>() else {
                    tracing::warn!("unlit_forward: UnlitPipelineRes missing");
                    return;
                };
                let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                    tracing::warn!("unlit_forward: CameraUniformBuffer missing");
                    return;
                };
                let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                    tracing::warn!("unlit_forward: DrawLists missing");
                    return;
                };
                let lit_pipeline = world.get_resource::<LitPipelineRes>();
                let stylized_pipeline = world.get_resource::<StylizedPipelineRes>();
                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    tracing::warn!("unlit_forward: camera bind group lookup failed");
                    return;
                };
                let lit_light_bg = lighting.bind(world, res, LightingVariant::Lights);
                let mut all_draws_encoded = Self::forward_inputs_complete(
                    &draw_lists,
                    lit_pipeline.is_some(),
                    stylized_pipeline.is_some(),
                    lit_light_bg.is_some(),
                );

                let table_bg = crate::pbr_features::instance_table_group(world, res);
                {
                    let pass = ctx.pass();
                    pass.set_bind_group(0, camera_bg, &[]);
                    pass.set_bind_group(1, &pipeline_res.empty_bg, &[]);

                    let unlit_encoded =
                        try_draw_opaque_buckets(pass, world, res, batch_buffers, &[OpaqueBucket::Unlit], |spec| {
                            match spec {
                                BatchPipelineSpec::Unlit { alpha, double_sided } => pipeline_res
                                    .pipeline_for(resolve_alpha(*alpha), *double_sided)
                                    .map(ResolvedPipelines::One),
                                _ => Err(acacia_gpu::GpuError::Command("unexpected unlit spec".into())),
                            }
                        });
                    if let Some(encoded) = unlit_encoded {
                        all_draws_encoded &= encoded;
                    } else if let Some(instances) = table_bg {
                        all_draws_encoded &= super::forward_draws::draw_unlit_commands(
                            pass,
                            res,
                            &pipeline_res,
                            &draw_lists.unlit,
                            instances,
                        );
                    }

                    if let Some(light_bg) = lit_light_bg.as_ref() {
                        pass.set_bind_group(0, camera_bg, &[]);
                        pass.set_bind_group(1, light_bg, &[]);

                        if let Some(lit_pipeline) = lit_pipeline {
                            let lit_encoded = try_draw_opaque_buckets(
                                pass,
                                world,
                                res,
                                batch_buffers,
                                &[OpaqueBucket::Lit],
                                |spec| match spec {
                                    BatchPipelineSpec::Lit { alpha, crossfade } => lit_pipeline
                                        .pipeline_for_with_crossfade(resolve_alpha(*alpha), *crossfade)
                                        .map(ResolvedPipelines::One),
                                    _ => Err(acacia_gpu::GpuError::Command("unexpected lit spec".into())),
                                },
                            );
                            if let Some(encoded) = lit_encoded {
                                all_draws_encoded &= encoded;
                            } else if let Some(instances) = table_bg {
                                all_draws_encoded &= super::forward_draws::draw_lit_commands(
                                    pass,
                                    res,
                                    &lit_pipeline,
                                    &draw_lists.lit,
                                    instances,
                                );
                            }
                        }

                        if let Some(stylized_pipeline) = stylized_pipeline {
                            let stylized_encoded = try_draw_opaque_buckets(
                                pass,
                                world,
                                res,
                                batch_buffers,
                                &[OpaqueBucket::Stylized],
                                |spec| match spec {
                                    BatchPipelineSpec::Stylized { alpha, crossfade } => stylized_pipeline
                                        .pipeline_for_with_crossfade(resolve_alpha(*alpha), *crossfade)
                                        .map(ResolvedPipelines::One),
                                    _ => Err(acacia_gpu::GpuError::Command("unexpected stylized spec".into())),
                                },
                            );
                            if let Some(encoded) = stylized_encoded {
                                all_draws_encoded &= encoded;
                            } else if let Some(instances) = table_bg {
                                all_draws_encoded &= super::forward_draws::draw_stylized_commands(
                                    pass,
                                    res,
                                    &stylized_pipeline,
                                    &draw_lists.stylized,
                                    instances,
                                );
                            }
                        }

                        let authored_encoded = try_draw_opaque_buckets(
                            pass,
                            world,
                            res,
                            batch_buffers,
                            &[OpaqueBucket::AuthoredOpaque],
                            |spec| match spec {
                                BatchPipelineSpec::Authored { pipelines } => {
                                    let resolved = pipelines
                                        .iter()
                                        .map(|handle| res.pipelines.get_render(*handle))
                                        .collect::<Result<Vec<_>, _>>()?;
                                    Ok(ResolvedPipelines::Many(resolved))
                                }
                                _ => Err(acacia_gpu::GpuError::Command("unexpected authored spec".into())),
                            },
                        );
                        if let Some(encoded) = authored_encoded {
                            all_draws_encoded &= encoded;
                        } else if let Some(instances) = table_bg {
                            for command in &draw_lists.authored_opaque {
                                all_draws_encoded &= super::project_material::draw_authored_command(
                                    pass, command, res, camera_bg, light_bg, instances,
                                );
                            }
                        }
                    }
                }
                Self::record_ssr_completion(ssr_attempt.as_deref(), all_draws_encoded);
            });
        });
    }
}
