use super::*;

mod resources;

use resources::forward_plus_bind_group;

/// Forward unlit pass for opaque geometry.
pub struct OpaqueUnlitFeature;

impl RenderFeature for OpaqueUnlitFeature {
    fn id(&self) -> &'static str {
        "acacia::opaque_unlit"
    }

    fn name(&self) -> &str {
        "Opaque Unlit"
    }

    fn description(&self) -> &str {
        "Forward unlit pass for opaque geometry"
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let target_settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let hdr_format = target_settings.hdr_format;
        let depth_format = target_settings.depth_format;

        // Opt-in to the homogeneous GPU-driven instanced draw path. Active only
        // when the GpuDrivenDraw resource is present and enabled AND the graph
        // exposes the buffers GpuCullFeature produces. Absent the resource (the
        // default), this stays false and the legacy loop runs unchanged.
        let gpu_driven_enabled = world
            .get_resource::<GpuDrivenDraw>()
            .map(|g| g.enabled)
            .unwrap_or(false);
        // The GPU-driven LIT path (slice 5) is the lit-sub-pass sibling: its
        // batches are gated by `LitGpuDrivenDraw` and fed by the SAME cull
        // buffers (the producer guarantees it is mutually exclusive with the
        // unlit GPU-driven path per frame, so only one ever drives the cull).
        // Either path needs the `unlit_forward` pass to declare the cull buffers
        // as reads so the graph wires them in.
        let lit_gpu_driven_enabled = world
            .get_resource::<crate::gpu_driven_lit::LitGpuDrivenDraw>()
            .map(|g| g.enabled)
            .unwrap_or(false);

        graph.add_pass("unlit_forward", |b| {
            acacia_render3d::depend_on_skinned_deformation(b);
            b.write_color("hdr", hdr_format);
            // When the deferred pipeline has already written depth (via
            // GBufferFeature), we must only *read* it so we do not become a
            // new writer.  Becoming a writer would make us the last writer of
            // depth while deferred_lighting still has a read edge on depth,
            // creating a 1->2->1 cycle in the render graph.
            //
            // When used standalone (no prior depth), we create the depth
            // resource ourselves so the render pass has a depth attachment.
            if b.has_resource("depth") {
                b.read_depth("depth");
            } else {
                b.write_depth("depth", depth_format);
            }
            let has_forward_plus = b.has_resource("forward_plus_params")
                && b.has_resource("forward_plus_clusters")
                && b.has_resource("forward_plus_light_indices");
            if has_forward_plus {
                b.read_buffer("forward_plus_params");
                b.read_buffer("forward_plus_clusters");
                b.read_buffer("forward_plus_light_indices");
            }
            // GPU-driven instanced draw is active only when an opt-in resource
            // (unlit `GpuDrivenDraw` or lit `LitGpuDrivenDraw`) is enabled AND
            // the GPU culling buffers exist in this graph. Both consume the same
            // cull buffers, so the read declarations are shared.
            let cull_buffers_present = b.has_resource("instance_data")
                && b.has_resource("visible_instances")
                && b.has_resource("indirect_args");
            let gpu_driven = gpu_driven_enabled && cull_buffers_present;
            let lit_gpu_driven = lit_gpu_driven_enabled && cull_buffers_present;
            if gpu_driven || lit_gpu_driven {
                b.read_buffer("instance_data");
                b.read_buffer("visible_instances");
                b.read_buffer("indirect_args");
            }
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
                let light_buffer = world.get_resource::<LightBuffer3D>();
                let indirect_args = if res.gpu.supports_multi_draw_indirect() {
                    world
                        .get_resource::<IndirectDrawBuffer>()
                        .and_then(|indirect| indirect.gpu_buffer())
                        .and_then(|handle| res.buffers.get(handle).ok())
                } else {
                    None
                };
                let forward_plus_bg = lit_pipeline
                    .as_deref()
                    .and_then(|pipeline| forward_plus_bind_group(res, pipeline));

                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    tracing::warn!("unlit_forward: camera bind group lookup failed");
                    return;
                };
                let lit_light_bg = light_buffer.and_then(|buffer| {
                    res.bind_groups
                        .get_group(buffer.bind_group)
                        .map_err(|_| {
                            tracing::warn!("unlit_forward: light bind group lookup failed");
                        })
                        .ok()
                });
                let Some(instance_buffer) = world.get_resource::<InstanceGpuBuffer>() else {
                    tracing::warn!("unlit_forward: InstanceGpuBuffer missing");
                    return;
                };
                let Ok(instance_bg) = res.bind_groups.get_group(instance_buffer.bind_group) else {
                    tracing::warn!("unlit_forward: instance bind group lookup failed");
                    return;
                };

                // GPU-driven instanced draw: when enabled and the GPU culling
                // buffers resolve, draw on the GPU-driven path. The compacted
                // `visible_instances` list is consumed via a two-binding group-4
                // bind group built inline from graph buffers. Two variants:
                //   * homogeneous (#4): one shared mesh, ONE draw_indexed_indirect.
                //   * multi-batch (#5): K distinct meshes concatenated into one
                //     vertex+index buffer, ONE multi_draw_indexed_indirect.
                if gpu_driven {
                    let resolve = |name: &str| {
                        res.resource_names
                            .get(name)
                            .and_then(|&id| res.allocations.buffer_handle(id))
                            .and_then(|handle| res.buffers.get(handle).ok())
                    };
                    // Live routing keeps ineligible commands for the legacy loop.
                    let coexist_state =
                        world.get_resource::<crate::gpu_driven_unlit::UnlitGpuDrivenState>();
                    let shared = draw_lists
                        .unlit
                        .iter()
                        .find(|cmd| !cmd.material_passes.contains(MaterialPassMask::TRANSPARENT));
                    // Multi-batch parameters, if the opt-in resource carries them.
                    let batches = world
                        .get_resource::<GpuDrivenDraw>()
                        .and_then(|g| g.batches.clone());
                    // Coexistence uses the producer's eligible group-3 representative.
                    let representative_mbg = coexist_state
                        .as_deref()
                        .map(|s| s.representative_material_bg)
                        .or_else(|| {
                            shared.and_then(|cmd| {
                                cmd.material_bind_group_for(MaterialPassMask::FORWARD)
                            })
                        });
                    // The homogeneous (#4) index-count patch still needs the
                    // shared command's index count; multi-batch (#5) does not.
                    let homogeneous_index_count = shared.map(|cmd| cmd.gpu_mesh.index_count);
                    if let (
                        Some(material_bind_group),
                        Some(instance_data),
                        Some(visible_instances),
                        Some(indirect_buffer),
                    ) = (
                        representative_mbg,
                        resolve("instance_data"),
                        resolve("visible_instances"),
                        resolve("indirect_args"),
                    ) {
                        let material_ok = res.bind_groups.get_group(material_bind_group).ok();
                        // Vertex/index buffers: the unified pair for multi-batch,
                        // else the shared mesh's own buffers (homogeneous #4). The
                        // homogeneous path has no unified buffers, so it sources
                        // geometry from the shared unlit command directly.
                        let (vb, ib) = match &batches {
                            Some(mb) => (
                                res.buffers.get(mb.vertex_buffer).ok(),
                                res.buffers.get(mb.index_buffer).ok(),
                            ),
                            None => shared
                                .map(|cmd| {
                                    (
                                        res.buffers.get(cmd.vertex_buffer()).ok(),
                                        res.buffers.get(cmd.gpu_mesh.index_buffer).ok(),
                                    )
                                })
                                .unwrap_or((None, None)),
                        };
                        if let (Some(mat_bg), Some(vb), Some(ib)) = (material_ok, vb, ib) {
                            // Only homogeneous culling needs its index count patched.
                            if let (None, Some(index_count)) = (&batches, homogeneous_index_count) {
                                ctx.write_buffer(indirect_buffer, 0, &index_count.to_le_bytes());
                            }
                            let Ok(group4) =
                                res.gpu
                                    .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                                        label: Some("unlit_gpu_driven_instances"),
                                        layout: &pipeline_res.gpu_driven_instance_bgl,
                                        entries: &[
                                            acacia_gpu::api::BindGroupEntry {
                                                binding: 0,
                                                resource: instance_data.as_entire_binding(),
                                            },
                                            acacia_gpu::api::BindGroupEntry {
                                                binding: 1,
                                                resource: visible_instances.as_entire_binding(),
                                            },
                                        ],
                                    })
                            else {
                                tracing::warn!("unlit_forward: GPU-driven bind group failed");
                                return;
                            };
                            // Bindless multi-material path (#15): active only
                            // when `BindlessDraw { enabled: true }` AND a
                            // `BindlessTextures` registry (with a built group-5
                            // bind group) are present AND the adapter compiled
                            // the bindless pipeline. Then we draw with
                            // `bindless_pipeline` and bind the group-5 texture
                            // array; each instance samples its own albedo by its
                            // `material_id`. Otherwise this is exactly the #4/#5
                            // path (gpu_driven_pipeline, no group 5).
                            let bindless_registry =
                                world.get_resource::<crate::bindless::BindlessTextures>();
                            let bindless = world
                                .get_resource::<crate::draw::BindlessDraw>()
                                .map(|b| b.enabled)
                                .unwrap_or(false)
                                .then(|| {
                                    let registry = bindless_registry.as_deref()?;
                                    let bind_group = registry.bind_group()?;
                                    let pipeline = pipeline_res.bindless_pipeline.as_ref()?;
                                    Some((pipeline, bind_group))
                                })
                                .flatten();
                            let supports_multi_draw = res.gpu.supports_multi_draw_indirect();
                            let pass = ctx.pass();
                            match bindless {
                                Some((bindless_pipeline, _)) => {
                                    pass.set_pipeline(bindless_pipeline)
                                }
                                None => pass.set_pipeline(&pipeline_res.gpu_driven_pipeline),
                            }
                            pass.set_bind_group(0, camera_bg, &[]);
                            // Groups 1 and 2 use the empty layout on this path
                            // (the GPU-driven shader has no per-draw model
                            // uniform). They are bound with empty_bg only to
                            // satisfy wgpu's "all layout slots bound" rule.
                            pass.set_bind_group(1, &pipeline_res.empty_bg, &[]);
                            pass.set_bind_group(2, &pipeline_res.empty_bg, &[]);
                            pass.set_bind_group(3, mat_bg, &[]);
                            pass.set_bind_group(4, &group4, &[]);
                            // Group 5: the bindless texture array, only on the
                            // bindless path (the bindless pipeline layout is the
                            // sole one declaring it).
                            if let Some((_, bindless_bg)) = bindless {
                                pass.set_bind_group(5, bindless_bg, &[]);
                            }
                            pass.set_vertex_buffer(0, vb.slice(..));
                            pass.set_index_buffer(
                                ib.slice(..),
                                acacia_gpu::api::IndexFormat::Uint32,
                            );
                            match &batches {
                                Some(mb) => {
                                    // ONE multi_draw_indexed_indirect over the K
                                    // per-batch args. `dispatch_indirect_draws`
                                    // collapses to a single GPU call when
                                    // MULTI_DRAW_INDIRECT is present and falls back
                                    // to K draw_indexed_indirect calls otherwise --
                                    // both reference the same per-batch args range.
                                    let mut dispatcher =
                                        RenderPassDispatcher::new(pass, indirect_buffer);
                                    dispatch_indirect_draws(
                                        &mut dispatcher,
                                        supports_multi_draw,
                                        0,
                                        mb.batch_count,
                                    );
                                }
                                None => {
                                    pass.draw_indexed_indirect(indirect_buffer, 0);
                                }
                            }
                        }
                    }
                    // Standalone GPU-driven lists must not be drawn a second time.
                    if coexist_state.is_none() {
                        return;
                    }
                }

                // Sub-pass 1: opaque + cutoff (front-to-back). On the coexistence
                // path this iterates only the ineligible leftover unlit commands
                // (the producer removed the eligible ones, drawn GPU-driven
                // above); on the pure-legacy path it iterates every unlit command.
                // Either way it re-sets its own pipeline (`current_pipeline` starts
                // `None`) and re-binds groups 0/1/4 here plus per-command 2/3, so
                // any bind state left by the GPU-driven draw is fully overwritten.
                let mut current_pipeline: Option<&acacia_gpu::api::RenderPipeline> = None;
                {
                    let pass = ctx.pass();
                    pass.set_bind_group(0, camera_bg, &[]);
                    pass.set_bind_group(1, &pipeline_res.empty_bg, &[]);
                    pass.set_bind_group(4, instance_bg, &[]);

                    for cmd in &draw_lists.unlit {
                        if cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) {
                            continue;
                        }
                        let target_pipeline =
                            pipeline_res.pipeline_for(cmd.alpha_mode, cmd.double_sided);
                        let target_ptr = target_pipeline as *const acacia_gpu::api::RenderPipeline;
                        let need_switch = current_pipeline
                            .map(|p| !std::ptr::eq(p, target_ptr))
                            .unwrap_or(true);
                        if need_switch {
                            pass.set_pipeline(target_pipeline);
                            current_pipeline = Some(target_pipeline);
                        }

                        let Ok(model_bg) = res.bind_groups.get_group(cmd.model_bind_group) else {
                            continue;
                        };
                        pass.set_bind_group(2, model_bg, &[]);

                        let Some(material_bind_group) =
                            cmd.material_bind_group_for(MaterialPassMask::FORWARD)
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

                    if let (Some(lit_pipeline), Some(light_bg)) = (lit_pipeline, lit_light_bg) {
                        // GPU-driven LIT branch (slice 5). When the lit producer
                        // published `LitGpuDrivenState` this frame, the eligible
                        // lit opaque/cutoff draws were batched and removed from
                        // `draw_lists.lit`; draw them here in ONE bindless
                        // `multi_draw_indexed_indirect` (each instance sampling
                        // its own albedo + per-material params, incl. shininess,
                        // from the group-6 bindless array), then fall through to
                        // the legacy lit loop below for the ineligible leftovers,
                        // in the SAME render pass. Active only NON-Forward+ (the
                        // producer keeps Forward+ frames fully legacy) and only
                        // when the bindless lit pipeline compiled + the cull
                        // buffers resolve. Absent the state, this whole block is
                        // skipped and the legacy lit loop draws every lit command.
                        let lit_state =
                            world.get_resource::<crate::gpu_driven_lit::LitGpuDrivenState>();
                        if let Some(lit_state) = lit_state {
                            let resolve = |name: &str| {
                                res.resource_names
                                    .get(name)
                                    .and_then(|&id| res.allocations.buffer_handle(id))
                                    .and_then(|handle| res.buffers.get(handle).ok())
                            };
                            let lit_batches = world
                                .get_resource::<crate::gpu_driven_lit::LitGpuDrivenDraw>()
                                .filter(|g| g.enabled)
                                .and_then(|g| g.batches.clone());
                            let bindless_registry =
                                world.get_resource::<crate::bindless::BindlessTextures>();
                            let bindless = bindless_registry
                                .as_deref()
                                .and_then(|registry| registry.bind_group());
                            if let (
                                Some(bindless_pipeline),
                                Some(bindless_bg),
                                Some(mb),
                                Ok(mat_bg),
                                Some(instance_data),
                                Some(visible_instances),
                                Some(indirect_buffer),
                            ) = (
                                lit_pipeline.bindless_pipeline.as_ref(),
                                bindless,
                                lit_batches,
                                res.bind_groups
                                    .get_group(lit_state.representative_material_bg),
                                resolve("instance_data"),
                                resolve("visible_instances"),
                                resolve("indirect_args"),
                            ) {
                                if let (Some(vb), Some(ib)) = (
                                    res.buffers.get(mb.vertex_buffer).ok(),
                                    res.buffers.get(mb.index_buffer).ok(),
                                ) {
                                    let Ok(group4) = res.gpu.create_bind_group(
                                        &acacia_gpu::api::BindGroupDescriptor {
                                            label: Some("lit_gpu_driven_instances"),
                                            layout: &lit_pipeline.gpu_driven_instance_bgl,
                                            entries: &[
                                                acacia_gpu::api::BindGroupEntry {
                                                    binding: 0,
                                                    resource: instance_data.as_entire_binding(),
                                                },
                                                acacia_gpu::api::BindGroupEntry {
                                                    binding: 1,
                                                    resource: visible_instances.as_entire_binding(),
                                                },
                                            ],
                                        },
                                    ) else {
                                        tracing::warn!(
                                            "unlit_forward: lit GPU-driven bind group failed"
                                        );
                                        return;
                                    };
                                    let supports_multi_draw =
                                        res.gpu.supports_multi_draw_indirect();
                                    pass.set_pipeline(bindless_pipeline);
                                    pass.set_bind_group(0, camera_bg, &[]);
                                    pass.set_bind_group(1, light_bg, &[]);
                                    // Groups 2 (model) and 5 (forward-plus) use
                                    // the empty layout on this path; bound only to
                                    // satisfy wgpu's "all layout slots bound" rule.
                                    pass.set_bind_group(2, &lit_pipeline.empty_bg, &[]);
                                    pass.set_bind_group(3, mat_bg, &[]);
                                    pass.set_bind_group(4, &group4, &[]);
                                    pass.set_bind_group(5, &lit_pipeline.empty_bg, &[]);
                                    pass.set_bind_group(6, bindless_bg, &[]);
                                    pass.set_vertex_buffer(0, vb.slice(..));
                                    pass.set_index_buffer(
                                        ib.slice(..),
                                        acacia_gpu::api::IndexFormat::Uint32,
                                    );
                                    let mut dispatcher =
                                        RenderPassDispatcher::new(pass, indirect_buffer);
                                    dispatch_indirect_draws(
                                        &mut dispatcher,
                                        supports_multi_draw,
                                        0,
                                        mb.batch_count,
                                    );
                                }
                            }
                        }

                        current_pipeline = None;
                        pass.set_bind_group(0, camera_bg, &[]);
                        pass.set_bind_group(1, light_bg, &[]);
                        pass.set_bind_group(4, instance_bg, &[]);
                        if let Some(bg) = forward_plus_bg.as_ref() {
                            pass.set_bind_group(5, bg, &[]);
                        }
                        let use_forward_plus = forward_plus_bg.is_some();
                        for cmd in &draw_lists.lit {
                            if cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) {
                                continue;
                            }
                            let target_pipeline = lit_pipeline.pipeline_for_mode_with_crossfade(
                                cmd.alpha_mode,
                                use_forward_plus,
                                cmd.crossfade,
                            );
                            let target_ptr =
                                target_pipeline as *const acacia_gpu::api::RenderPipeline;
                            let need_switch = current_pipeline
                                .map(|p| !std::ptr::eq(p, target_ptr))
                                .unwrap_or(true);
                            if need_switch {
                                pass.set_pipeline(target_pipeline);
                                current_pipeline = Some(target_pipeline);
                            }

                            let Ok(model_bg) = res.bind_groups.get_group(cmd.model_bind_group)
                            else {
                                continue;
                            };
                            pass.set_bind_group(2, model_bg, &[]);

                            let Some(material_bind_group) =
                                cmd.material_bind_group_for(MaterialPassMask::FORWARD)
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
                            pass.set_index_buffer(
                                ib.slice(..),
                                acacia_gpu::api::IndexFormat::Uint32,
                            );

                            if let (Some(indirect_buffer), Some(offset)) =
                                (indirect_args, cmd.indirect_args_offset)
                            {
                                let mut dispatcher =
                                    RenderPassDispatcher::new(pass, indirect_buffer);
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
                    }

                    if let (Some(stylized_pipeline), Some(light_bg)) =
                        (stylized_pipeline, lit_light_bg)
                    {
                        current_pipeline = None;
                        pass.set_bind_group(0, camera_bg, &[]);
                        pass.set_bind_group(1, light_bg, &[]);
                        pass.set_bind_group(4, instance_bg, &[]);
                        for cmd in &draw_lists.stylized {
                            if cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) {
                                continue;
                            }
                            let target_pipeline = stylized_pipeline
                                .pipeline_for_with_crossfade(cmd.alpha_mode, cmd.crossfade);
                            let target_ptr =
                                target_pipeline as *const acacia_gpu::api::RenderPipeline;
                            let need_switch = current_pipeline
                                .map(|p| !std::ptr::eq(p, target_ptr))
                                .unwrap_or(true);
                            if need_switch {
                                pass.set_pipeline(target_pipeline);
                                current_pipeline = Some(target_pipeline);
                            }

                            let Ok(model_bg) = res.bind_groups.get_group(cmd.model_bind_group)
                            else {
                                continue;
                            };
                            pass.set_bind_group(2, model_bg, &[]);

                            let Some(material_bind_group) =
                                cmd.material_bind_group_for(MaterialPassMask::FORWARD)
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
                            pass.set_index_buffer(
                                ib.slice(..),
                                acacia_gpu::api::IndexFormat::Uint32,
                            );

                            if let (Some(indirect_buffer), Some(offset)) =
                                (indirect_args, cmd.indirect_args_offset)
                            {
                                let mut dispatcher =
                                    RenderPassDispatcher::new(pass, indirect_buffer);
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
                    }

                    if let (Some(light_bg), Some(pipelines)) = (
                        lit_light_bg,
                        world.get_resource::<acacia_gpu::PipelineCache>(),
                    ) {
                        for command in &draw_lists.authored_opaque {
                            super::project_material::draw_authored_command(
                                pass,
                                command,
                                &pipelines,
                                res.buffers,
                                res.bind_groups,
                                camera_bg,
                                light_bg,
                                instance_bg,
                                indirect_args,
                                res.gpu.supports_multi_draw_indirect(),
                            );
                        }
                    }
                }
            });
        });
    }
}
