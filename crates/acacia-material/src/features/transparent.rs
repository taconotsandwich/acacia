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
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn warm(
        &self,
        world: &World,
        path: acacia_render::feature::RenderingPath,
    ) -> Result<(), String> {
        use crate::warmup::WarmPass;
        crate::warmup::warm_pass(world, WarmPass::Builtin { transparent: true }, path)
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let target_settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let hdr_format = target_settings.hdr_format;

        let scene = graph.scene_color().to_owned();
        graph.add_pass("transparent", |b| {
            acacia_render3d::depend_on_skinned_deformation(b);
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
                let indirect_args = if res.gpu.supports_multi_draw_indirect() {
                    world
                        .get_resource::<IndirectDrawBuffer>()
                        .and_then(|indirect| indirect.gpu_buffer())
                        .and_then(|handle| res.buffers.get(handle).ok())
                } else {
                    None
                };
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

                let instance_indices = draw_lists.instance_indices();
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
                        if let (Some(light_bg), Ok(authored_camera)) = (
                            lit_light_bg.as_ref(),
                            res.bind_groups.get_group(camera_ub.bind_group),
                        ) {
                            super::project_material::draw_authored_command(
                                pass,
                                &draw_lists.authored_transparent[authored_index],
                                res,
                                authored_camera,
                                light_bg,
                                indirect_args,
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
                            let (Some(pipeline), Some(light_bg)) =
                                (lit_pipeline.as_deref(), lit_light_bg.as_ref())
                            else {
                                continue;
                            };
                            (
                                pipeline
                                    .pipeline_for_with_crossfade(AlphaMode::Blend, cmd.crossfade),
                                light_bg,
                            )
                        }
                        MaterialPipelineKind::Pbr => {
                            let (Some(pipeline), Some(light_bg)) =
                                (pbr_pipeline.as_deref(), pbr_light_bg.as_ref())
                            else {
                                continue;
                            };
                            (
                                pipeline.lookup(PbrVariantKey {
                                    pass: PbrPass::Transparent,
                                    crossfade: cmd.crossfade,
                                    double_sided: cmd.double_sided,
                                    instances: false,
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
                                pipeline
                                    .pipeline_for_with_crossfade(AlphaMode::Blend, cmd.crossfade),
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
                        current_pipeline = Some(target);
                    }
                    if current_kind != Some(cmd.pipeline_kind) {
                        pass.set_bind_group(0, camera_bg, &[]);
                        pass.set_bind_group(1, scene_bg, &[]);
                        current_kind = Some(cmd.pipeline_kind);
                    }

                    let Ok(model_bg) = res.bind_groups.get_group(cmd.model_bind_group) else {
                        continue;
                    };
                    pass.set_bind_group(2, model_bg, &[]);

                    let Some(material_bind_group) =
                        cmd.material_bind_group_for(MaterialPassMask::TRANSPARENT)
                    else {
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
                    pass.set_index_buffer(ib.slice(..), acacia_gpu::api::IndexFormat::Uint32);

                    if let (Some(indirect_buffer), Some(offset)) =
                        (indirect_args, cmd.indirect_args_offset)
                    {
                        let mut dispatcher = RenderPassDispatcher::new(pass, indirect_buffer);
                        dispatch_indirect_draws(
                            &mut dispatcher,
                            res.gpu.supports_multi_draw_indirect(),
                            offset,
                            1,
                        );
                    } else {
                        let index = instance_indices
                            .get(&cmd.entity_index)
                            .copied()
                            .unwrap_or(0);
                        pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, index..index + 1);
                    }
                }
            });
        });
    }
}
