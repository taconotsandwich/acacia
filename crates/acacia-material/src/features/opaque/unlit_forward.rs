use acacia_gpu::TextureFormat;
use acacia_render::material::MaterialPassTag;
use acacia_render::{
    GraphTextureDesc, RenderGraph, RenderGraphContext, RenderPassContext, RenderResources, RenderSortCriteria,
    RendererListDesc,
};

use crate::opaque_batches::draw::{CompactBufferIds, ResolvedPipelines, try_draw_opaque_buckets};
use crate::opaque_batches::{
    AlphaVariant, BatchPipelineSpec, OPAQUE_COMPACTED_INSTANCES_BUFFER, OPAQUE_INDIRECT_ARGS_BUFFER, OpaqueBucket,
};

use super::*;

fn resolve_alpha(variant: AlphaVariant) -> AlphaMode {
    match variant {
        AlphaVariant::Opaque => AlphaMode::Opaque,
        AlphaVariant::Cutoff => AlphaMode::Cutoff(0.5),
        AlphaVariant::Blend => AlphaMode::Blend,
    }
}

impl AcaciaOpaqueFeature {
    pub(super) fn add_unlit_forward_passes(graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
        let (hdr_format, depth_format) = acacia_render::engine::world(ctx)
            .and_then(|world| world.get_resource::<RenderTargetSettings>())
            .map(|settings| {
                (
                    acacia_gpu::engine::texture_format_from_rhi(settings.hdr_format)
                        .unwrap_or(TextureFormat::Rgba16Float),
                    acacia_gpu::engine::texture_format_from_rhi(settings.depth_format)
                        .unwrap_or(TextureFormat::Depth32Float),
                )
            })
            .unwrap_or((TextureFormat::Rgba16Float, TextureFormat::Depth32Float));

        if let Some(world) = acacia_render::engine::world(ctx) {
            let rhi = acacia_render::engine::rhi_graph_mut(graph);
            crate::opaque_batches::compact::ensure_gpu_cull_pass(rhi, world);
            let _ = acacia_post::SsrTemporalState::producer_attempt(
                world,
                rhi,
                acacia_post::ssr_temporal::SsrProducer::Opaque,
            );
        }

        let color = match graph.camera_color() {
            Some(handle) => handle,
            None => match graph.create_texture(GraphTextureDesc::new("hdr", hdr_format)) {
                Ok(handle) => handle,
                Err(error) => {
                    tracing::warn!("unlit_forward: failed to declare hdr target: {error}");
                    return;
                }
            },
        };
        let existing_depth = graph.camera_depth();
        let depth = match existing_depth {
            Some(handle) => handle,
            None => match graph.create_texture(GraphTextureDesc::new("depth", depth_format)) {
                Ok(handle) => handle,
                Err(error) => {
                    tracing::warn!("unlit_forward: failed to declare depth target: {error}");
                    return;
                }
            },
        };

        let cluster_handles: Option<[acacia_render::RenderBufferHandle; 2]> =
            ["light_cluster_params", "light_clusters"]
                .iter()
                .map(|name| acacia_render::engine::buffer_handle(graph, name))
                .collect::<Option<Vec<_>>>()
                .and_then(|v| v.try_into().ok());
        let compact_handles = acacia_render::engine::buffer_handle(graph, OPAQUE_INDIRECT_ARGS_BUFFER).zip(
            acacia_render::engine::buffer_handle(graph, OPAQUE_COMPACTED_INSTANCES_BUFFER),
        );
        let shadow_textures: Vec<_> = [
            "shadow_atlas",
            "shadow_cascades",
            "shadow_point_cubes",
            "shadow_spot_array",
        ]
        .iter()
        .filter_map(|name| graph.texture(name))
        .collect();

        if let Err(error) = graph.add_raster_pass("unlit_forward", |pass| {
            pass.write_color(color)?;
            // Read depth when deferred GBuffer already wrote it to avoid a 1->2->1 cycle.
            if existing_depth.is_some() {
                pass.read_depth(depth)?;
            } else {
                pass.write_depth(depth)?;
            }
            if let Some(clusters) = cluster_handles {
                for handle in clusters {
                    pass.read_buffer(handle)?;
                }
            }
            if let Some((indirect, compacted)) = compact_handles {
                pass.read_buffer(indirect)?;
                pass.read_buffer(compacted)?;
            }
            for shadow in &shadow_textures {
                pass.read_texture(*shadow)?;
            }
            pass.draw_renderer_list(
                RendererListDesc::new(MaterialPassTag::OPAQUE).with_sort_criteria(RenderSortCriteria::CommonOpaque),
            )?;
            Ok(())
        }) {
            tracing::warn!("unlit_forward: failed to add pass: {error}");
        }
    }

    pub(crate) fn execute_unlit_forward_draws(
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        res: &RenderResources<'_>,
        lighting: &LightingInputs,
        batch_buffers: Option<CompactBufferIds>,
    ) {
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

            let unlit_encoded = try_draw_opaque_buckets(
                pass,
                world,
                res,
                batch_buffers,
                &[OpaqueBucket::Unlit],
                |spec| match spec {
                    BatchPipelineSpec::ShaderGraph { pipeline, .. } => {
                        res.pipelines.get_render(*pipeline).map(ResolvedPipelines::Graph)
                    }
                    BatchPipelineSpec::Unlit {
                        alpha,
                        double_sided,
                        shader,
                    } => pipeline_res
                        .family(shader)
                        .and_then(|family| family.pipeline_for(resolve_alpha(*alpha), *double_sided))
                        .map(ResolvedPipelines::One),
                    _ => Err(acacia_gpu::GpuError::Command("unexpected unlit spec".into())),
                },
            );
            if let Some(encoded) = unlit_encoded {
                all_draws_encoded &= encoded;
            } else if let Some(instances) = table_bg {
                all_draws_encoded &=
                    super::forward_draws::draw_unlit_commands(pass, res, &pipeline_res, &draw_lists.unlit, instances);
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
                    let stylized_encoded =
                        try_draw_opaque_buckets(pass, world, res, batch_buffers, &[OpaqueBucket::Stylized], |spec| {
                            match spec {
                                BatchPipelineSpec::Stylized { alpha, crossfade } => stylized_pipeline
                                    .pipeline_for_with_crossfade(resolve_alpha(*alpha), *crossfade)
                                    .map(ResolvedPipelines::One),
                                _ => Err(acacia_gpu::GpuError::Command("unexpected stylized spec".into())),
                            }
                        });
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

        let ssr_attempt = acacia_post::SsrTemporalState::active_attempt(world);
        Self::record_ssr_completion(ssr_attempt.as_deref(), all_draws_encoded);
    }
}
