use super::*;

/// Directional cascades per output and persistent local shadow maps per frame.
pub struct ShadowFeature;

impl RenderFeature for ShadowFeature {
    fn id(&self) -> &'static str {
        "acacia::shadow_csm"
    }

    fn name(&self) -> &str {
        "Shadow Maps"
    }

    fn description(&self) -> &str {
        "Shadow map depth passes for directional, point, and spot lights"
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Depth("shadow_atlas".into())]
    }

    fn build_frame(&self, graph: &mut RenderGraph, world: &World) {
        super::local_passes::build_frame(graph, world);
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let config = world
            .get_resource::<ShadowConfig>()
            .map(|config| config.clone())
            .unwrap_or_default();
        let atlas_size = config.atlas_size.max(1);

        // Cascades render via the multiview cascade-array path when the device
        // supports multiview (build-time flag seeded from the device) and the
        // config asks for at least one cascade. `prepare_shadows` makes the same
        // choice from the same device capability, so the depth render path and
        // the lit sampling path agree.
        let multiview_view_count = world
            .get_resource::<MultiviewSupport>()
            .map(|support| *support)
            .unwrap_or_default()
            .0;
        let cascade_count = config.cascade_count.clamp(1, MAX_CASCADES as u32);
        let use_multiview = config.cascade_count >= 1 && multiview_view_count >= cascade_count;
        let cascade_resolution = cascade_array_resolution(&config, cascade_count);

        if let Some(maps) = world.get_resource::<LocalShadowMaps>() {
            maps.import(graph);
        }

        // Multiview cascade pass: one draw broadcast across all cascade layers of
        // the `shadow_cascades` depth array, each layer receiving its cascade's
        // view-projection via `@builtin(view_index)`.
        if use_multiview {
            graph.add_pass("shadow_cascades", move |b| {
                acacia_render3d::depend_on_skinned_deformation(b);
                b.write_depth_array(
                    "shadow_cascades",
                    acacia_gpu::api::TextureFormat::Depth32Float,
                    cascade_resolution,
                    cascade_count,
                );
                b.set_multiview(cascade_count);
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(shadow_state) = world.get_resource::<ShadowState>() else {
                        return;
                    };
                    let Some(shadow_pipeline) = world.get_resource::<ShadowDepthPipelineRes>()
                    else {
                        return;
                    };
                    let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                        return;
                    };
                    let Some(cascade_pipeline) = shadow_pipeline.cascade_pipeline.as_ref() else {
                        return;
                    };
                    if shadow_state.cascades.is_empty() || draw_lists_empty(&draw_lists) {
                        return;
                    }

                    let indirect_args = indirect_args_buffer(world, res);
                    let Ok(cascade_vp_buf) = res.buffers.get(shadow_pipeline.cascade_vp_buffer)
                    else {
                        return;
                    };
                    let Ok(cascade_vp_bg) =
                        res.gpu
                            .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                                label: Some("shadow_cascade_vp_array"),
                                layout: &shadow_pipeline.cascade_vp_bg_layout,
                                entries: &[acacia_gpu::api::BindGroupEntry {
                                    binding: 0,
                                    resource: cascade_vp_buf.as_entire_binding(),
                                }],
                            })
                    else {
                        tracing::warn!("failed to create cascade shadow bind group");
                        return;
                    };

                    let pass = ctx.pass();
                    pass.set_pipeline(cascade_pipeline);
                    // The whole array layer is the cascade; viewport spans it.
                    let res_f = cascade_resolution as f32;
                    pass.set_viewport(0.0, 0.0, res_f, res_f, 0.0, 1.0);
                    pass.set_scissor_rect(0, 0, cascade_resolution, cascade_resolution);
                    pass.set_bind_group(0, &cascade_vp_bg, &[]);
                    // One draw per caster, broadcast across all cascade layers.
                    draw_shadow_casters(
                        pass,
                        &draw_lists,
                        res,
                        indirect_args,
                        (
                            cascade_pipeline,
                            shadow_pipeline.static_cascade_pipeline.as_ref().unwrap(),
                        ),
                    );
                });
            });
        }

        // 2D atlas pass: always produced (the lit pipeline binds `shadow_atlas`).
        // It carries directional cascade tiles when multiview is unavailable.
        graph.add_pass("shadow_csm", move |b| {
            acacia_render3d::depend_on_skinned_deformation(b);
            b.write_depth_region(
                "shadow_atlas",
                acacia_gpu::api::TextureFormat::Depth32Float,
                acacia_gpu::api::Extent3d {
                    width: atlas_size,
                    height: atlas_size,
                    depth_or_array_layers: 1,
                },
            );
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(shadow_state) = world.get_resource::<ShadowState>() else {
                    return;
                };
                let Some(shadow_pipeline) = world.get_resource::<ShadowDepthPipelineRes>() else {
                    return;
                };
                let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                    return;
                };
                let indirect_args = indirect_args_buffer(world, res);

                // Cascades only tile the atlas in the fallback (non-multiview)
                // path; otherwise they live in the `shadow_cascades` array.
                let cascade_tiles: &[CascadeData] = if use_multiview {
                    &[]
                } else {
                    &shadow_state.cascades
                };

                if cascade_tiles.is_empty() || draw_lists_empty(&draw_lists) {
                    return;
                }

                let pass = ctx.pass();
                pass.set_pipeline(&shadow_pipeline.pipeline);

                let shadow_views = cascade_tiles
                    .iter()
                    .map(|cascade| (cascade.view_proj, cascade.viewport));

                for (tile, (vp, viewport)) in shadow_views.enumerate() {
                    let [x, y, w, h] = viewport;

                    pass.set_viewport(x as f32, y as f32, w as f32, h as f32, 0.0, 1.0);
                    pass.set_scissor_rect(x, y, w, h);

                    let vp_data = vp.to_cols_array_2d();
                    let vp_bytes = bytemuck::bytes_of(&vp_data);
                    let stream = shadow_pipeline.tile_view_projections.get(tile);
                    let written = stream.write(res.gpu, vp_bytes, |buffer, bytes| {
                        pass.write_buffer_before(buffer, 0, bytes);
                    });
                    let Ok(vp_buffer) = written else {
                        tracing::warn!("failed to create shadow view-projection buffer");
                        continue;
                    };

                    let Ok(light_vp_bg) =
                        res.gpu
                            .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                                label: Some("shadow_light_vp"),
                                layout: &shadow_pipeline.light_vp_bg_layout,
                                entries: &[acacia_gpu::api::BindGroupEntry {
                                    binding: 0,
                                    resource: vp_buffer.as_entire_binding(),
                                }],
                            })
                    else {
                        tracing::warn!("failed to create shadow view-projection bind group");
                        continue;
                    };

                    pass.set_bind_group(0, &light_vp_bg, &[]);
                    draw_shadow_casters(
                        pass,
                        &draw_lists,
                        res,
                        indirect_args,
                        (&shadow_pipeline.pipeline, &shadow_pipeline.static_pipeline),
                    );
                }
            });
        });
    }
}

/// Whether the draw lists contain no geometry across all opaque sources.
pub(super) fn draw_lists_empty(draw_lists: &DrawLists) -> bool {
    draw_lists.gbuffer.is_empty()
        && draw_lists.unlit.is_empty()
        && draw_lists.lit.is_empty()
        && draw_lists.stylized.is_empty()
        && draw_lists.forward_pbr.is_empty()
}

/// Resolve the GPU-driven indirect draw buffer, if any is bound this frame.
pub(super) fn indirect_args_buffer<'a>(
    world: &World,
    res: &'a RenderResources<'_>,
) -> Option<&'a acacia_gpu::api::Buffer> {
    if !res.gpu.supports_multi_draw_indirect() {
        return None;
    }

    world
        .get_resource::<IndirectDrawBuffer>()
        .and_then(|indirect| indirect.gpu_buffer())
        .and_then(|handle| res.buffers.get(handle).ok())
}

/// Draw every shadow-casting command once. The caller sets the pipeline,
/// viewport, and group-0 view-projection binding; this binds the per-draw model
/// (group 1) and issues the indexed draw. In a multiview pass the single draw is
/// broadcast across all cascade layers.
pub(super) fn draw_shadow_casters(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    draw_lists: &DrawLists,
    res: &RenderResources<'_>,
    indirect_args: Option<&acacia_gpu::api::Buffer>,
    pipelines: (
        &acacia_gpu::api::RenderPipeline,
        &acacia_gpu::api::RenderPipeline,
    ),
) {
    for cmd in draw_lists
        .gbuffer
        .iter()
        .chain(draw_lists.unlit.iter())
        .chain(draw_lists.lit.iter())
        .chain(draw_lists.stylized.iter())
        .chain(draw_lists.forward_pbr.iter())
    {
        if !cmd.casts_shadows || !cmd.material_passes.contains(MaterialPassMask::SHADOW) {
            continue;
        }
        pass.set_pipeline(if cmd.instances.is_some() {
            pipelines.1
        } else {
            pipelines.0
        });
        let Ok(model_bg) = res.bind_groups.get_group(cmd.model_bind_group) else {
            continue;
        };
        pass.set_bind_group(1, model_bg, &[]);

        let vertex_buffer = cmd.vertex_buffer();
        let Ok(vb) = res.buffers.get(vertex_buffer) else {
            continue;
        };
        pass.set_vertex_buffer(0, vb.slice(..));

        let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
            continue;
        };
        pass.set_index_buffer(ib.slice(..), acacia_gpu::api::IndexFormat::Uint32);

        if let (Some(indirect_buffer), Some(offset)) = (indirect_args, cmd.indirect_args_offset) {
            let mut dispatcher = RenderPassDispatcher::new(pass, indirect_buffer);
            dispatch_indirect_draws(
                &mut dispatcher,
                res.gpu.supports_multi_draw_indirect(),
                offset,
                1,
            );
        } else {
            pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, cmd.instance_range());
        }
    }
}
