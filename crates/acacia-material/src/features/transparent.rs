use super::*;
use crate::pbr::{PbrPass, PbrVariantKey};

/// Forward transparent pass for blend materials.
pub struct TransparentFeature;

impl RenderFeature for TransparentFeature {
    fn id(&self) -> &'static str {
        "acacia::transparent"
    }

    fn name(&self) -> &str {
        "Transparent"
    }

    fn description(&self) -> &str {
        "Forward transparent pass for blend materials"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth("depth".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn warm(&self, world: &World, path: acacia_render::feature::RenderingPath) -> Result<(), String> {
        use crate::warmup::WarmPass;
        crate::warmup::warm_pass(world, WarmPass::Builtin { transparent: true }, path)
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        crate::opaque_batches::compact::ensure_gpu_cull_pass(graph, world);
        let target_settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let hdr_format = target_settings.hdr_format;

        let scene = graph.scene_color().to_owned();
        graph.add_pass("transparent", |b| {
            acacia_render3d::depend_on_skinned_deformation(b);
            crate::opaque_batches::draw::declare_opaque_batch_reads(b);
            b.write_color(&scene, hdr_format);
            b.read_depth("depth");
            let lighting = LightingInputs::read(b);
            crate::vertex_media::VertexMedia::read(b);
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(unlit_pipeline) = world.get_resource::<UnlitPipelineRes>() else {
                    tracing::warn!("transparent: UnlitPipelineRes missing");
                    return;
                };
                let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                    tracing::warn!("transparent: CameraUniformBuffer missing");
                    return;
                };
                let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                    tracing::warn!("transparent: DrawLists missing");
                    return;
                };
                let lit_pipeline = world.get_resource::<LitPipelineRes>();
                let pbr_pipeline = world.get_resource::<PbrPipelineRes>();
                let stylized_pipeline = world.get_resource::<StylizedPipelineRes>();
                let Ok(media_bg) = camera_ub.media.bind(camera_ub.buffer, res) else {
                    tracing::warn!("transparent: camera bind group lookup failed");
                    return;
                };
                let camera_bg = &media_bg;
                // Lit, stylized and authored materials bind the lights; PBR
                // binds its own variant, with the shadows and environment.
                let lit_light_bg = lighting.bind(world, res, LightingVariant::Lights);
                let pbr_light_bg = pbr_pipeline
                    .as_deref()
                    .and_then(|pipeline| lighting.bind(world, res, pipeline.forward_lighting));

                let opaque_batches = world.get_resource::<crate::OpaqueBatches>();
                let gpu_cull = crate::opaque_batches::draw::TransparentIndirectTarget::resolve(world, res);
                let table_bg = crate::pbr_features::instance_table_group(world, res);
                if gpu_cull.is_none() && table_bg.is_none() {
                    tracing::warn!("transparent: instance table bind group missing");
                    return;
                }
                let pass = ctx.pass();
                // Track both the active kind (so we know whether to rebind the
                // per-kind bind groups) and the exact pipeline (so we
                // pick the LOD_CROSSFADE variant when a draw asks for it
                // without redundantly rebinding for a same-kind same-variant
                // run).
                let mut current_kind: Option<MaterialPipelineKind> = None;
                let mut current_pipeline: Option<acacia_gpu::api::RenderPipeline> = None;
                let mut builtin_index = draw_lists.transparent.len();
                let mut authored_index = draw_lists.authored_transparent.len();
                while builtin_index > 0 || authored_index > 0 {
                    let authored_next = if authored_index == 0 {
                        false
                    } else if builtin_index == 0 {
                        true
                    } else {
                        draw_lists.authored_transparent[authored_index - 1].sort_key
                            >= draw_lists.transparent[builtin_index - 1].sort_key
                    };
                    if authored_next {
                        authored_index -= 1;
                        current_kind = None;
                        current_pipeline = None;
                        if let (Some(light_bg), Ok(authored_camera)) =
                            (lit_light_bg.as_ref(), res.bind_groups.get_group(camera_ub.bind_group))
                        {
                            let indirect = gpu_cull.as_ref().zip(
                                opaque_batches
                                    .as_deref()
                                    .and_then(|batches| batches.authored_transparent_batch(authored_index)),
                            );
                            super::project_material::draw_authored_command(
                                pass,
                                &draw_lists.authored_transparent[authored_index],
                                res,
                                authored_camera,
                                light_bg,
                                table_bg,
                                indirect,
                            );
                        }
                        continue;
                    }

                    builtin_index -= 1;
                    let cmd = &draw_lists.transparent[builtin_index];
                    if !cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) {
                        continue;
                    }

                    let (target, scene_bg) = match cmd.pipeline_kind {
                        MaterialPipelineKind::Unlit => (
                            unlit_pipeline.pipeline_for(AlphaMode::Blend, cmd.double_sided),
                            &unlit_pipeline.empty_bg,
                        ),
                        MaterialPipelineKind::Lit => {
                            let (Some(pipeline), Some(light_bg)) = (lit_pipeline.as_deref(), lit_light_bg.as_ref())
                            else {
                                continue;
                            };
                            (
                                pipeline.pipeline_for_with_crossfade(AlphaMode::Blend, cmd.crossfade),
                                light_bg,
                            )
                        }
                        MaterialPipelineKind::Pbr => {
                            let (Some(pipeline), Some(light_bg)) = (pbr_pipeline.as_deref(), pbr_light_bg.as_ref())
                            else {
                                continue;
                            };
                            (
                                pipeline.lookup(PbrVariantKey {
                                    pass: PbrPass::Transparent,
                                    crossfade: cmd.crossfade,
                                    double_sided: cmd.double_sided,
                                }),
                                light_bg,
                            )
                        }
                        MaterialPipelineKind::Stylized => {
                            let (Some(pipeline), Some(light_bg)) =
                                (stylized_pipeline.as_deref(), lit_light_bg.as_ref())
                            else {
                                continue;
                            };
                            (
                                pipeline.pipeline_for_with_crossfade(AlphaMode::Blend, cmd.crossfade),
                                light_bg,
                            )
                        }
                    };
                    let target = match target {
                        Ok(target) => target,
                        Err(acacia_gpu::GpuError::PipelineNotReady) => continue,
                        Err(error) => {
                            tracing::warn!("transparent: pipeline lookup failed: {error}");
                            continue;
                        }
                    };
                    if current_pipeline.as_ref() != Some(&target) {
                        pass.set_pipeline(&target);
                        if gpu_cull.is_none()
                            && let Some(bg) = table_bg
                        {
                            pass.set_bind_group(2, bg, &[]);
                        }
                        current_pipeline = Some(target);
                    }
                    if current_kind != Some(cmd.pipeline_kind) {
                        pass.set_bind_group(0, camera_bg, &[]);
                        pass.set_bind_group(1, scene_bg, &[]);
                        current_kind = Some(cmd.pipeline_kind);
                    }

                    let Some(material_bind_group) = cmd.material_bind_group_for(MaterialPassMask::TRANSPARENT) else {
                        continue;
                    };
                    let Ok(mat_bg) = res.bind_groups.get_group(material_bind_group) else {
                        continue;
                    };
                    pass.set_bind_group(3, mat_bg, &[]);

                    let vertex_buffer = cmd.vertex_buffer();
                    let Ok(vb) = res.buffers.get(vertex_buffer) else {
                        continue;
                    };
                    pass.set_vertex_buffer(0, vb.slice(..));

                    let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
                        continue;
                    };
                    pass.set_index_buffer(ib.slice(..), acacia_rhi::IndexFormat::Uint32);

                    if let (Some(target), Some(batch)) = (
                        gpu_cull.as_ref(),
                        opaque_batches
                            .as_deref()
                            .and_then(|batches| batches.transparent_batch(builtin_index)),
                    ) {
                        target.draw(pass, res, batch);
                    } else if let Some(bg) = table_bg {
                        pass.set_bind_group(2, bg, &[]);
                        pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, cmd.instance_range());
                    }
                }
            });
        });
    }
}
