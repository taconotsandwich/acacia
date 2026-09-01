use super::*;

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

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let target_settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let hdr_format = target_settings.hdr_format;

        graph.add_pass("transparent", |b| {
            acacia_render3d::depend_on_skinned_deformation(b);
            b.write_color("hdr", hdr_format);
            b.read_depth("depth");
            let has_forward_plus = b.has_resource("forward_plus_params")
                && b.has_resource("forward_plus_clusters")
                && b.has_resource("forward_plus_light_indices");
            if has_forward_plus {
                b.read_buffer("forward_plus_params");
                b.read_buffer("forward_plus_clusters");
                b.read_buffer("forward_plus_light_indices");
            }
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
                let light_buffer = world.get_resource::<LightBuffer3D>();
                let indirect_args = if res.gpu.supports_multi_draw_indirect() {
                    world
                        .get_resource::<IndirectDrawBuffer>()
                        .and_then(|indirect| indirect.gpu_buffer())
                        .and_then(|handle| res.buffers.get(handle).ok())
                } else {
                    None
                };
                let forward_plus_bg = lit_pipeline.as_deref().and_then(|pipeline| {
                    let params_id = *res.resource_names.get("forward_plus_params")?;
                    let clusters_id = *res.resource_names.get("forward_plus_clusters")?;
                    let indices_id = *res.resource_names.get("forward_plus_light_indices")?;
                    let params_handle = res.allocations.buffer_handle(params_id)?;
                    let clusters_handle = res.allocations.buffer_handle(clusters_id)?;
                    let indices_handle = res.allocations.buffer_handle(indices_id)?;
                    let params_buffer = res.buffers.get(params_handle).ok()?;
                    let clusters_buffer = res.buffers.get(clusters_handle).ok()?;
                    let indices_buffer = res.buffers.get(indices_handle).ok()?;
                    res.gpu
                        .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                            label: Some("forward_plus_lighting"),
                            layout: &pipeline.forward_plus_bg_layout,
                            entries: &[
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 0,
                                    resource: params_buffer.as_entire_binding(),
                                },
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 1,
                                    resource: clusters_buffer.as_entire_binding(),
                                },
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 2,
                                    resource: indices_buffer.as_entire_binding(),
                                },
                            ],
                        })
                        .ok()
                });

                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    tracing::warn!("transparent: camera bind group lookup failed");
                    return;
                };
                let lit_light_bg = light_buffer.and_then(|buffer| {
                    res.bind_groups
                        .get_group(buffer.bind_group)
                        .map_err(|_| {
                            tracing::warn!("transparent: light bind group lookup failed");
                        })
                        .ok()
                });
                let Some(instance_buffer) = world.get_resource::<InstanceGpuBuffer>() else {
                    tracing::warn!("transparent: InstanceGpuBuffer missing");
                    return;
                };
                let Ok(instance_bg) = res.bind_groups.get_group(instance_buffer.bind_group) else {
                    tracing::warn!("transparent: instance bind group lookup failed");
                    return;
                };

                let pass = ctx.pass();
                let use_forward_plus = forward_plus_bg.is_some();
                // Track both the active kind (so we know whether to rebind the
                // per-kind bind groups) and the exact pipeline pointer (so we
                // pick the LOD_CROSSFADE variant when a draw asks for it
                // without redundantly rebinding for a same-kind same-variant
                // run).
                let mut current_kind: Option<MaterialPipelineKind> = None;
                let mut current_pipeline_ptr: Option<*const acacia_gpu::api::RenderPipeline> = None;
                let pipelines = world.get_resource::<acacia_gpu::PipelineCache>();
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
                        current_pipeline_ptr = None;
                        if let (Some(pipelines), Some(light_bg)) =
                            (pipelines.as_deref(), lit_light_bg)
                        {
                            super::project_material::draw_authored_command(
                                pass,
                                &draw_lists.authored_transparent[authored_index],
                                pipelines,
                                res.buffers,
                                res.bind_groups,
                                camera_bg,
                                light_bg,
                                instance_bg,
                                indirect_args,
                                res.gpu.supports_multi_draw_indirect(),
                            );
                        }
                        continue;
                    }

                    builtin_index -= 1;
                    let cmd = &draw_lists.transparent[builtin_index];
                    if !cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) {
                        continue;
                    }

                    match cmd.pipeline_kind {
                        MaterialPipelineKind::Unlit => {
                            // Unlit has no crossfade variant.
                            let target =
                                unlit_pipeline.pipeline_for(AlphaMode::Blend, cmd.double_sided);
                            let target_ptr = target as *const acacia_gpu::api::RenderPipeline;
                            if current_pipeline_ptr != Some(target_ptr) {
                                pass.set_pipeline(target);
                                current_pipeline_ptr = Some(target_ptr);
                            }
                            if current_kind != Some(MaterialPipelineKind::Unlit) {
                                pass.set_bind_group(0, camera_bg, &[]);
                                pass.set_bind_group(1, &unlit_pipeline.empty_bg, &[]);
                                pass.set_bind_group(4, instance_bg, &[]);
                                current_kind = Some(MaterialPipelineKind::Unlit);
                            }
                        }
                        MaterialPipelineKind::Lit => {
                            let (Some(lit_pipeline), Some(light_bg)) =
                                (lit_pipeline.as_deref(), lit_light_bg.as_ref())
                            else {
                                continue;
                            };
                            let target = lit_pipeline.pipeline_for_mode_with_crossfade(
                                AlphaMode::Blend,
                                use_forward_plus,
                                cmd.crossfade,
                            );
                            let target_ptr = target as *const acacia_gpu::api::RenderPipeline;
                            if current_pipeline_ptr != Some(target_ptr) {
                                pass.set_pipeline(target);
                                current_pipeline_ptr = Some(target_ptr);
                            }
                            if current_kind != Some(MaterialPipelineKind::Lit) {
                                pass.set_bind_group(0, camera_bg, &[]);
                                pass.set_bind_group(1, *light_bg, &[]);
                                pass.set_bind_group(4, instance_bg, &[]);
                                if let Some(bg) = forward_plus_bg.as_ref() {
                                    pass.set_bind_group(5, bg, &[]);
                                }
                                current_kind = Some(MaterialPipelineKind::Lit);
                            }
                        }
                        MaterialPipelineKind::Pbr => {
                            let (Some(pbr_pipeline), Some(light_bg)) =
                                (pbr_pipeline.as_deref(), lit_light_bg.as_ref())
                            else {
                                continue;
                            };
                            let target =
                                pbr_pipeline.transparent_pipeline(cmd.crossfade, cmd.double_sided);
                            let target_ptr = target as *const acacia_gpu::api::RenderPipeline;
                            if current_pipeline_ptr != Some(target_ptr) {
                                pass.set_pipeline(target);
                                current_pipeline_ptr = Some(target_ptr);
                            }
                            if current_kind != Some(MaterialPipelineKind::Pbr) {
                                pass.set_bind_group(0, camera_bg, &[]);
                                pass.set_bind_group(1, *light_bg, &[]);
                                pass.set_bind_group(4, instance_bg, &[]);
                                current_kind = Some(MaterialPipelineKind::Pbr);
                            }
                        }
                        MaterialPipelineKind::Stylized => {
                            let (Some(stylized_pipeline), Some(light_bg)) =
                                (stylized_pipeline.as_deref(), lit_light_bg.as_ref())
                            else {
                                continue;
                            };
                            let target = stylized_pipeline
                                .pipeline_for_with_crossfade(AlphaMode::Blend, cmd.crossfade);
                            let target_ptr = target as *const acacia_gpu::api::RenderPipeline;
                            if current_pipeline_ptr != Some(target_ptr) {
                                pass.set_pipeline(target);
                                current_pipeline_ptr = Some(target_ptr);
                            }
                            if current_kind != Some(MaterialPipelineKind::Stylized) {
                                pass.set_bind_group(0, camera_bg, &[]);
                                pass.set_bind_group(1, *light_bg, &[]);
                                pass.set_bind_group(4, instance_bg, &[]);
                                current_kind = Some(MaterialPipelineKind::Stylized);
                            }
                        }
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
                        pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, 0..1);
                    }
                }
            });
        });
    }
}
