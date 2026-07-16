use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::RenderTargetSettings;
use acacia_render::{dispatch_indirect_draws, IndirectDrawBuffer, WgpuPassDispatcher};
use wgpu::util::DeviceExt;

use crate::camera_uniforms::CameraUniformBuffer;
use crate::draw::{DrawLists, GpuDrivenDraw};
use crate::instance_gpu_buffer::InstanceGpuBuffer;
use crate::light_buffer::LightBuffer;
use crate::lit::LitPipelineRes;
use crate::material::{AlphaMode, MaterialPassMask, MaterialPipelineKind};
use crate::pbr::PbrPipelineRes;
use crate::stylized::StylizedPipelineRes;
use crate::unlit::{FullscreenPipelineRes, UnlitPipelineRes};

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
            .copied()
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
                let light_buffer = world.get_resource::<LightBuffer>();
                let indirect_args = if res.gpu.supports_multi_draw_indirect() {
                    world
                        .get_resource::<IndirectDrawBuffer>()
                        .and_then(|indirect| indirect.gpu_buffer())
                        .and_then(|handle| res.buffers.get(handle).ok())
                } else {
                    None
                };
                let forward_plus_bg = lit_pipeline.and_then(|pipeline| {
                    let params_id = *res.resource_names.get("forward_plus_params")?;
                    let clusters_id = *res.resource_names.get("forward_plus_clusters")?;
                    let indices_id = *res.resource_names.get("forward_plus_light_indices")?;
                    let params_handle = res.allocations.buffer_handle(params_id)?;
                    let clusters_handle = res.allocations.buffer_handle(clusters_id)?;
                    let indices_handle = res.allocations.buffer_handle(indices_id)?;
                    let params_buffer = res.buffers.get(params_handle).ok()?;
                    let clusters_buffer = res.buffers.get(clusters_handle).ok()?;
                    let indices_buffer = res.buffers.get(indices_handle).ok()?;
                    Some(
                        res.gpu
                            .device()
                            .create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("forward_plus_lighting"),
                                layout: &pipeline.forward_plus_bg_layout,
                                entries: &[
                                    wgpu::BindGroupEntry {
                                        binding: 0,
                                        resource: params_buffer.as_entire_binding(),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 1,
                                        resource: clusters_buffer.as_entire_binding(),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 2,
                                        resource: indices_buffer.as_entire_binding(),
                                    },
                                ],
                            }),
                    )
                });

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
                    // The live producer publishes `UnlitGpuDrivenState` when it
                    // routes eligible draws through this path AND leaves any
                    // ineligible "leftovers" in `draw_lists.unlit`. Its presence
                    // is the coexistence signal: it carries the group-3
                    // representative captured from an ELIGIBLE (neutral-uniform)
                    // command, and tells us to fall through to the legacy loop
                    // (now iterating only the leftovers) after the GPU-driven
                    // draw. When absent (the standalone #4/#5/#15 paths) we keep
                    // the prior behaviour: derive the representative from the
                    // shared unlit command and `return` after drawing.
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
                    // Group-3 representative. In the coexistence path it MUST be
                    // the eligible (neutral-uniform) bind group the producer
                    // captured -- the leftover commands now in `draw_lists.unlit`
                    // may be ineligible (non-neutral), so the `shared` find can no
                    // longer be trusted as the representative there. The bindless
                    // fragment shader multiplies this one uniform into every
                    // instance's albedo, so a non-neutral representative would
                    // corrupt the whole batch.
                    let representative_mbg = coexist_state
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
                            // Homogeneous (#4): the cull zeroes the whole args
                            // record and only accumulates `instance_count`, so the
                            // shared mesh's index count is patched here. Multi-batch
                            // (#5): each batch's `index_count` was pre-filled into
                            // the cull's per-batch args via `MultiBatchArgs`, so no
                            // patch is needed (and a 4-byte write would clobber only
                            // batch 0 anyway).
                            if let (None, Some(index_count)) = (&batches, homogeneous_index_count) {
                                res.gpu.queue().write_buffer(
                                    indirect_buffer,
                                    0,
                                    &index_count.to_le_bytes(),
                                );
                            }
                            let group4 =
                                res.gpu
                                    .device()
                                    .create_bind_group(&wgpu::BindGroupDescriptor {
                                        label: Some("unlit_gpu_driven_instances"),
                                        layout: &pipeline_res.gpu_driven_instance_bgl,
                                        entries: &[
                                            wgpu::BindGroupEntry {
                                                binding: 0,
                                                resource: instance_data.as_entire_binding(),
                                            },
                                            wgpu::BindGroupEntry {
                                                binding: 1,
                                                resource: visible_instances.as_entire_binding(),
                                            },
                                        ],
                                    });
                            // Bindless multi-material path (#15): active only
                            // when `BindlessDraw { enabled: true }` AND a
                            // `BindlessTextures` registry (with a built group-5
                            // bind group) are present AND the adapter compiled
                            // the bindless pipeline. Then we draw with
                            // `bindless_pipeline` and bind the group-5 texture
                            // array; each instance samples its own albedo by its
                            // `material_id`. Otherwise this is exactly the #4/#5
                            // path (gpu_driven_pipeline, no group 5).
                            let bindless = world
                                .get_resource::<crate::draw::BindlessDraw>()
                                .map(|b| b.enabled)
                                .unwrap_or(false)
                                .then(|| {
                                    let registry = world
                                        .get_resource::<crate::bindless::BindlessTextures>()?;
                                    let bind_group = registry.bind_group()?;
                                    let pipeline = pipeline_res.bindless_pipeline.as_ref()?;
                                    Some((pipeline, bind_group))
                                })
                                .flatten();
                            let supports_multi_draw = res.gpu.supports_multi_draw_indirect();
                            let pass = ctx.wgpu_pass();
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
                            pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                            match &batches {
                                Some(mb) => {
                                    // ONE multi_draw_indexed_indirect over the K
                                    // per-batch args. `dispatch_indirect_draws`
                                    // collapses to a single GPU call when
                                    // MULTI_DRAW_INDIRECT is present and falls back
                                    // to K draw_indexed_indirect calls otherwise --
                                    // both reference the same per-batch args range.
                                    let mut dispatcher =
                                        WgpuPassDispatcher::new(pass, indirect_buffer);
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
                    // Coexistence (slice 3): when the live producer published
                    // `UnlitGpuDrivenState`, it removed only the ELIGIBLE commands
                    // from `draw_lists.unlit`, leaving the INELIGIBLE leftovers in
                    // the list. Fall through to the legacy loop below to draw
                    // those leftovers in the SAME render pass (shared color +
                    // depth attachment; the opaque depth test resolves ordering),
                    // so eligible (GPU-driven) and ineligible (legacy) unlit draws
                    // coexist. When the state is absent (the standalone #4/#5/#15
                    // draw paths) the list still holds the GPU-driven command, so
                    // we must NOT re-draw it -- return as before.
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
                let mut current_pipeline: Option<&wgpu::RenderPipeline> = None;
                {
                    let pass = ctx.wgpu_pass();
                    pass.set_bind_group(0, camera_bg, &[]);
                    pass.set_bind_group(1, &pipeline_res.empty_bg, &[]);
                    pass.set_bind_group(4, instance_bg, &[]);

                    for cmd in &draw_lists.unlit {
                        if cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) {
                            continue;
                        }
                        let target_pipeline =
                            pipeline_res.pipeline_for(cmd.alpha_mode, cmd.double_sided);
                        let target_ptr = target_pipeline as *const wgpu::RenderPipeline;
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
                        pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);

                        if let (Some(indirect_buffer), Some(offset)) =
                            (indirect_args, cmd.indirect_args_offset)
                        {
                            let mut dispatcher = WgpuPassDispatcher::new(pass, indirect_buffer);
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
                            let bindless = world
                                .get_resource::<crate::bindless::BindlessTextures>()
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
                                    let group4 = res.gpu.device().create_bind_group(
                                        &wgpu::BindGroupDescriptor {
                                            label: Some("lit_gpu_driven_instances"),
                                            layout: &lit_pipeline.gpu_driven_instance_bgl,
                                            entries: &[
                                                wgpu::BindGroupEntry {
                                                    binding: 0,
                                                    resource: instance_data.as_entire_binding(),
                                                },
                                                wgpu::BindGroupEntry {
                                                    binding: 1,
                                                    resource: visible_instances.as_entire_binding(),
                                                },
                                            ],
                                        },
                                    );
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
                                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                                    let mut dispatcher =
                                        WgpuPassDispatcher::new(pass, indirect_buffer);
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
                            let target_ptr = target_pipeline as *const wgpu::RenderPipeline;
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
                            pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);

                            if let (Some(indirect_buffer), Some(offset)) =
                                (indirect_args, cmd.indirect_args_offset)
                            {
                                let mut dispatcher = WgpuPassDispatcher::new(pass, indirect_buffer);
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

                    if let Some(stylized_pipeline) = stylized_pipeline {
                        current_pipeline = None;
                        pass.set_bind_group(0, camera_bg, &[]);
                        pass.set_bind_group(1, &stylized_pipeline.empty_bg, &[]);
                        pass.set_bind_group(4, instance_bg, &[]);
                        for cmd in &draw_lists.stylized {
                            if cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) {
                                continue;
                            }
                            let target_pipeline = stylized_pipeline
                                .pipeline_for_with_crossfade(cmd.alpha_mode, cmd.crossfade);
                            let target_ptr = target_pipeline as *const wgpu::RenderPipeline;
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
                            pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);

                            if let (Some(indirect_buffer), Some(offset)) =
                                (indirect_args, cmd.indirect_args_offset)
                            {
                                let mut dispatcher = WgpuPassDispatcher::new(pass, indirect_buffer);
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
                }
            });
        });
    }
}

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
            .copied()
            .unwrap_or_default();
        let hdr_format = target_settings.hdr_format;

        graph.add_pass("transparent", |b| {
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
                let light_buffer = world.get_resource::<LightBuffer>();
                let indirect_args = if res.gpu.supports_multi_draw_indirect() {
                    world
                        .get_resource::<IndirectDrawBuffer>()
                        .and_then(|indirect| indirect.gpu_buffer())
                        .and_then(|handle| res.buffers.get(handle).ok())
                } else {
                    None
                };
                let forward_plus_bg = lit_pipeline.and_then(|pipeline| {
                    let params_id = *res.resource_names.get("forward_plus_params")?;
                    let clusters_id = *res.resource_names.get("forward_plus_clusters")?;
                    let indices_id = *res.resource_names.get("forward_plus_light_indices")?;
                    let params_handle = res.allocations.buffer_handle(params_id)?;
                    let clusters_handle = res.allocations.buffer_handle(clusters_id)?;
                    let indices_handle = res.allocations.buffer_handle(indices_id)?;
                    let params_buffer = res.buffers.get(params_handle).ok()?;
                    let clusters_buffer = res.buffers.get(clusters_handle).ok()?;
                    let indices_buffer = res.buffers.get(indices_handle).ok()?;
                    Some(
                        res.gpu
                            .device()
                            .create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("forward_plus_lighting"),
                                layout: &pipeline.forward_plus_bg_layout,
                                entries: &[
                                    wgpu::BindGroupEntry {
                                        binding: 0,
                                        resource: params_buffer.as_entire_binding(),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 1,
                                        resource: clusters_buffer.as_entire_binding(),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 2,
                                        resource: indices_buffer.as_entire_binding(),
                                    },
                                ],
                            }),
                    )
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

                let pass = ctx.wgpu_pass();
                let use_forward_plus = forward_plus_bg.is_some();
                // Track both the active kind (so we know whether to rebind the
                // per-kind bind groups) and the exact pipeline pointer (so we
                // pick the LOD_CROSSFADE variant when a draw asks for it
                // without redundantly rebinding for a same-kind same-variant
                // run).
                let mut current_kind: Option<MaterialPipelineKind> = None;
                let mut current_pipeline_ptr: Option<*const wgpu::RenderPipeline> = None;
                for cmd in draw_lists.transparent.iter().rev() {
                    if !cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) {
                        continue;
                    }

                    match cmd.pipeline_kind {
                        MaterialPipelineKind::Unlit => {
                            // Unlit has no crossfade variant.
                            let target =
                                unlit_pipeline.pipeline_for(AlphaMode::Blend, cmd.double_sided);
                            let target_ptr = target as *const wgpu::RenderPipeline;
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
                            let (Some(lit_pipeline), Some(light_bg)) = (lit_pipeline, lit_light_bg)
                            else {
                                continue;
                            };
                            let target = lit_pipeline.pipeline_for_mode_with_crossfade(
                                AlphaMode::Blend,
                                use_forward_plus,
                                cmd.crossfade,
                            );
                            let target_ptr = target as *const wgpu::RenderPipeline;
                            if current_pipeline_ptr != Some(target_ptr) {
                                pass.set_pipeline(target);
                                current_pipeline_ptr = Some(target_ptr);
                            }
                            if current_kind != Some(MaterialPipelineKind::Lit) {
                                pass.set_bind_group(0, camera_bg, &[]);
                                pass.set_bind_group(1, light_bg, &[]);
                                pass.set_bind_group(4, instance_bg, &[]);
                                if let Some(bg) = forward_plus_bg.as_ref() {
                                    pass.set_bind_group(5, bg, &[]);
                                }
                                current_kind = Some(MaterialPipelineKind::Lit);
                            }
                        }
                        MaterialPipelineKind::Pbr => {
                            let (Some(pbr_pipeline), Some(light_bg)) = (pbr_pipeline, lit_light_bg)
                            else {
                                continue;
                            };
                            let target =
                                pbr_pipeline.transparent_pipeline(cmd.crossfade, cmd.double_sided);
                            let target_ptr = target as *const wgpu::RenderPipeline;
                            if current_pipeline_ptr != Some(target_ptr) {
                                pass.set_pipeline(target);
                                current_pipeline_ptr = Some(target_ptr);
                            }
                            if current_kind != Some(MaterialPipelineKind::Pbr) {
                                pass.set_bind_group(0, camera_bg, &[]);
                                pass.set_bind_group(1, light_bg, &[]);
                                pass.set_bind_group(4, instance_bg, &[]);
                                current_kind = Some(MaterialPipelineKind::Pbr);
                            }
                        }
                        MaterialPipelineKind::Stylized => {
                            let Some(stylized_pipeline) = stylized_pipeline else {
                                continue;
                            };
                            let target = stylized_pipeline
                                .pipeline_for_with_crossfade(AlphaMode::Blend, cmd.crossfade);
                            let target_ptr = target as *const wgpu::RenderPipeline;
                            if current_pipeline_ptr != Some(target_ptr) {
                                pass.set_pipeline(target);
                                current_pipeline_ptr = Some(target_ptr);
                            }
                            if current_kind != Some(MaterialPipelineKind::Stylized) {
                                pass.set_bind_group(0, camera_bg, &[]);
                                pass.set_bind_group(1, &stylized_pipeline.empty_bg, &[]);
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
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);

                    if let (Some(indirect_buffer), Some(offset)) =
                        (indirect_args, cmd.indirect_args_offset)
                    {
                        let mut dispatcher = WgpuPassDispatcher::new(pass, indirect_buffer);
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

/// Settings for fullscreen tone mapping.
#[derive(Debug, Clone)]
pub struct TonemapConfig {
    pub exposure: f32,
    pub contrast: f32,
}

impl Default for TonemapConfig {
    fn default() -> Self {
        Self {
            exposure: 1.0,
            contrast: 1.0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TonemapParamsGpu {
    exposure: f32,
    contrast: f32,
    _padding: [f32; 2],
}

/// Fullscreen ACES filmic tone mapping with linear-to-sRGB conversion.
pub struct TonemapFeature {
    config: TonemapConfig,
}

impl TonemapFeature {
    pub fn new() -> Self {
        Self {
            config: TonemapConfig::default(),
        }
    }

    pub fn with_config(config: TonemapConfig) -> Self {
        Self { config }
    }
}

impl Default for TonemapFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for TonemapFeature {
    fn id(&self) -> &'static str {
        "acacia::tonemap"
    }

    fn name(&self) -> &str {
        "Tonemap"
    }

    fn description(&self) -> &str {
        "Fullscreen ACES filmic tone mapping with linear-to-sRGB conversion"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let exposure = self.config.exposure;
        let contrast = self.config.contrast;
        let ldr_format = world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .unwrap_or_default()
            .ldr_format;

        graph.add_pass("tonemap", |b| {
            let input = if b.has_resource("color_graded_hdr") {
                "color_graded_hdr"
            } else if b.has_resource("bloomed_hdr") {
                "bloomed_hdr"
            } else {
                "hdr"
            };
            b.read(input);
            b.write_color("ldr", ldr_format);
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(fs_res) = world.get_resource::<FullscreenPipelineRes>() else {
                    tracing::warn!("tonemap: FullscreenPipelineRes missing");
                    return;
                };

                let Some(&hdr_id) = res.resource_names.get(input) else {
                    tracing::warn!("tonemap: {input} resource not found");
                    return;
                };
                let Some(hdr_handle) = res.allocations.texture_handle(hdr_id) else {
                    tracing::warn!("tonemap: {input} texture handle missing");
                    return;
                };
                let Ok(hdr_view) = res.textures.view(hdr_handle) else {
                    tracing::warn!("tonemap: {input} texture view failed");
                    return;
                };

                let params = TonemapParamsGpu {
                    exposure,
                    contrast,
                    _padding: [0.0; 2],
                };
                let params_buffer =
                    res.gpu
                        .device()
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("tonemap_params"),
                            contents: bytemuck::bytes_of(&params),
                            usage: wgpu::BufferUsages::UNIFORM,
                        });

                let bind_group = res
                    .gpu
                    .device()
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("tonemap_bg"),
                        layout: &fs_res.tonemap_bg_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(hdr_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(&fs_res.sampler),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: params_buffer.as_entire_binding(),
                            },
                        ],
                    });

                let Some(pipeline) = fs_res.tonemap_pipeline_for(ldr_format) else {
                    tracing::warn!("tonemap: unsupported LDR format {ldr_format:?}");
                    return;
                };

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);
            });
        });
    }
}

/// Blit LDR result to the swapchain surface.
pub struct CompositeFeature;

impl RenderFeature for CompositeFeature {
    fn id(&self) -> &'static str {
        "acacia::composite"
    }

    fn name(&self) -> &str {
        "Composite"
    }

    fn description(&self) -> &str {
        "Blit LDR result to the swapchain surface"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT.into(),
        )]
    }

    fn build(&self, graph: &mut RenderGraph, _world: &World) {
        let (viewport_x, viewport_y, viewport_width, viewport_height) = graph.viewport_rect();

        graph.add_pass("composite", |b| {
            let input = if b.has_resource("anti_aliased_ldr") {
                "anti_aliased_ldr"
            } else {
                "ldr"
            };
            b.read(input);
            b.write_to("swapchain");
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(fs_res) = world.get_resource::<FullscreenPipelineRes>() else {
                    tracing::warn!("composite: FullscreenPipelineRes missing");
                    return;
                };

                let Some(&ldr_id) = res.resource_names.get(input) else {
                    tracing::warn!("composite: {input} resource not found");
                    return;
                };
                let Some(ldr_handle) = res.allocations.texture_handle(ldr_id) else {
                    tracing::warn!("composite: {input} texture handle missing");
                    return;
                };
                let Ok(ldr_view) = res.textures.view(ldr_handle) else {
                    tracing::warn!("composite: {input} texture view failed");
                    return;
                };
                let target_format = res
                    .resource_names
                    .get("swapchain")
                    .and_then(|id| res.allocations.texture_handle(*id))
                    .and_then(|handle| res.textures.format(handle).ok())
                    .unwrap_or(wgpu::TextureFormat::Rgba8UnormSrgb);

                let bind_group = res
                    .gpu
                    .device()
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("composite_bg"),
                        layout: &fs_res.composite_bg_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(ldr_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(&fs_res.sampler),
                            },
                        ],
                    });

                let Some(pipeline) = fs_res.composite_pipeline_for(target_format) else {
                    tracing::warn!("composite: unsupported target format {target_format:?}");
                    return;
                };

                let pass = ctx.wgpu_pass();
                pass.set_viewport(
                    viewport_x as f32,
                    viewport_y as f32,
                    viewport_width as f32,
                    viewport_height as f32,
                    0.0,
                    1.0,
                );
                pass.set_scissor_rect(viewport_x, viewport_y, viewport_width, viewport_height);
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_gpu::TextureHandle;
    use acacia_render::debug::compiled_pass_names;

    #[test]
    fn unlit_feature_requires_nothing() {
        let feature = OpaqueUnlitFeature;
        let requires = feature.requires();
        assert!(requires.is_empty());
    }

    #[test]
    fn unlit_feature_produces_hdr_and_depth() {
        let feature = OpaqueUnlitFeature;
        let produces = feature.produces();
        assert!(produces.contains(&PipelineSlot::Color("hdr".into())));
        assert!(produces.contains(&PipelineSlot::Depth("depth".into())));
    }

    #[test]
    fn tonemap_feature_requires_hdr_produces_ldr() {
        let feature = TonemapFeature::new();
        assert!(feature
            .requires()
            .contains(&PipelineSlot::Color("hdr".into())));
        assert!(feature
            .produces()
            .contains(&PipelineSlot::Color("ldr".into())));
    }

    #[test]
    fn tonemap_params_gpu_layout() {
        assert_eq!(std::mem::size_of::<TonemapParamsGpu>(), 16);
    }

    #[test]
    fn composite_feature_requires_ldr_and_produces_frame_target() {
        let feature = CompositeFeature;
        assert!(feature
            .requires()
            .contains(&PipelineSlot::Color("ldr".into())));
        assert!(feature.produces().contains(&PipelineSlot::Color(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT.into()
        )));
    }

    #[test]
    fn frame_graph_pass_order() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        OpaqueUnlitFeature.build(&mut graph, &world);
        TonemapFeature::new().build(&mut graph, &world);

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        CompositeFeature.build(&mut graph, &world);
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);
        assert_eq!(names, vec!["unlit_forward", "tonemap", "composite"]);
    }

    #[test]
    fn pipeline_validates_with_pbr_and_unlit() {
        use crate::pbr_features::{DeferredLightingFeature, GBufferFeature};
        let mut pipeline = acacia_render::RenderPipeline::new();
        pipeline.add_feature(Box::new(GBufferFeature));
        pipeline.add_feature(Box::new(DeferredLightingFeature));
        pipeline.add_feature(Box::new(OpaqueUnlitFeature));
        pipeline.add_feature(Box::new(TonemapFeature::new()));
        pipeline.add_feature(Box::new(CompositeFeature));
        assert!(pipeline.validate().is_ok());
    }

    #[test]
    fn no_visible_entities_no_crash() {
        let mut graph = RenderGraph::new(64, 64);
        let world = World::new();

        OpaqueUnlitFeature.build(&mut graph, &world);
        TonemapFeature::new().build(&mut graph, &world);

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        CompositeFeature.build(&mut graph, &world);
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("should compile with empty world");
        assert_eq!(compiled.pass_order.len(), 3);
    }
}
