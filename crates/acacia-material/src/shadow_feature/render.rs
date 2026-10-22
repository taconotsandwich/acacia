use super::*;

/// Shadow map depth passes for directional cascades and local lights.
///
/// This feature produces the `shadow_atlas` depth resource. It runs before
/// the deferred lighting pass so that shadow data is available.
///
/// Directional lights use cascades. Point lights use six atlas tiles and spot
/// lights use one atlas tile. The actual depth rendering into the atlas is
/// performed per shadow tile.
pub struct ShadowFeature;

impl RenderFeature for ShadowFeature {
    fn id(&self) -> &'static str {
        "acacia::shadow_csm"
    }

    // Only deferred lighting reads the shadow atlas so far, and a pass whose
    // writes nobody reads fails the frame.
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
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

        // Point lights render their cube faces into the `shadow_point_cubes`
        // cube-array on the multiview path (same gate as the cascades). The atlas
        // pass then skips point faces; only spot tiles remain local on the atlas.
        let use_point_cube_array = multiview_view_count >= POINT_SHADOW_FACE_COUNT;
        let point_cube_resolution = point_cube_resolution(&config);
        // Distinct point-light cube indices present this frame (read from the
        // per-frame state populated by `prepare_shadows` in PreRender). One
        // windowed multiview pass is emitted per cube index.
        let point_cube_indices: Vec<u32> = if use_point_cube_array {
            let mut indices: Vec<u32> = world
                .get_resource::<ShadowState>()
                .map(|state| {
                    state
                        .local_shadows
                        .iter()
                        .filter(|s| s.kind == LocalShadowKind::PointFace)
                        .map(|s| s.point_cube_index)
                        .collect()
                })
                .unwrap_or_default();
            indices.sort_unstable();
            indices.dedup();
            indices
        } else {
            Vec::new()
        };

        // Spot lights render into per-spot layers of the `shadow_spot_array` depth
        // array on the multiview path (same gate as the cascades). The atlas pass
        // then skips spot tiles; only the fallback path keeps them on the atlas.
        let use_spot_array = multiview_view_count >= SPOT_MULTIVIEW_VIEWS;
        let spot_array_resolution = spot_array_resolution(&config);
        // Distinct spot multiview windows present this frame (each spot layer maps
        // to window `layer / SPOT_MULTIVIEW_VIEWS`). One windowed multiview pass is
        // emitted per window that holds at least one shadowed spot.
        let spot_windows: Vec<u32> = if use_spot_array {
            let mut windows: Vec<u32> = world
                .get_resource::<ShadowState>()
                .map(|state| {
                    state
                        .local_shadows
                        .iter()
                        .filter(|s| s.kind == LocalShadowKind::Spot)
                        .map(|s| s.spot_array_index / SPOT_MULTIVIEW_VIEWS)
                        .collect()
                })
                .unwrap_or_default();
            windows.sort_unstable();
            windows.dedup();
            windows
        } else {
            Vec::new()
        };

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

        // Multiview point-cube passes: one per shadowed point light, each
        // broadcasting its casters across the light's six cube faces (a window of
        // the shared `shadow_point_cubes` depth cube-array). `@builtin(view_index)`
        // selects the face; the six face VPs come from the light's sub-range of
        // the point-cube VP uniform. All passes target windows of the same array,
        // declared at its full `POINT_CUBE_ARRAY_LAYERS` layer count so they share
        // one physical texture.
        for &cube_index in &point_cube_indices {
            let base_layer = cube_index * POINT_SHADOW_FACE_COUNT;
            let pass_name = format!("shadow_point_cube_{cube_index}");
            graph.add_pass(&pass_name, move |b| {
                acacia_render3d::depend_on_skinned_deformation(b);
                b.write_depth_array_window(
                    "shadow_point_cubes",
                    acacia_gpu::api::TextureFormat::Depth32Float,
                    point_cube_resolution,
                    POINT_CUBE_ARRAY_LAYERS,
                    base_layer,
                    POINT_SHADOW_FACE_COUNT,
                );
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(shadow_pipeline) = world.get_resource::<ShadowDepthPipelineRes>()
                    else {
                        return;
                    };
                    let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                        return;
                    };
                    let Some(cube_pipeline) = shadow_pipeline.point_cube_pipeline.as_ref() else {
                        return;
                    };
                    if draw_lists_empty(&draw_lists) {
                        return;
                    }

                    let indirect_args = indirect_args_buffer(world, res);
                    let Ok(cube_vp_buf) = res.buffers.get(shadow_pipeline.point_cube_vp_buffer)
                    else {
                        return;
                    };

                    // Bind this light's six-face sub-range. The offset is a
                    // multiple of the uniform-offset alignment (the stride is
                    // padded to it); the bound size is exactly the six matrices.
                    let stride = shadow_pipeline.point_cube_vp_stride;
                    let vp_bytes = (POINT_SHADOW_FACE_COUNT as u64)
                        * std::mem::size_of::<[[f32; 4]; 4]>() as u64;
                    let Ok(cube_vp_bg) =
                        res.gpu
                            .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                                label: Some("shadow_point_cube_vp"),
                                layout: &shadow_pipeline.point_cube_vp_bg_layout,
                                entries: &[acacia_gpu::api::BindGroupEntry {
                                    binding: 0,
                                    resource: acacia_gpu::api::BindingResource::Buffer(
                                        acacia_gpu::api::BufferBinding {
                                            buffer: cube_vp_buf,
                                            offset: cube_index as u64 * stride,
                                            size: acacia_gpu::api::BufferSize::new(vp_bytes),
                                        },
                                    ),
                                }],
                            })
                    else {
                        tracing::warn!("failed to create point shadow bind group");
                        return;
                    };

                    let pass = ctx.pass();
                    pass.set_pipeline(cube_pipeline);
                    let res_f = point_cube_resolution as f32;
                    pass.set_viewport(0.0, 0.0, res_f, res_f, 0.0, 1.0);
                    pass.set_scissor_rect(0, 0, point_cube_resolution, point_cube_resolution);
                    pass.set_bind_group(0, &cube_vp_bg, &[]);
                    // One draw per caster, broadcast across the light's six faces.
                    draw_shadow_casters(
                        pass,
                        &draw_lists,
                        res,
                        indirect_args,
                        (
                            cube_pipeline,
                            shadow_pipeline.static_point_cube_pipeline.as_ref().unwrap(),
                        ),
                    );
                });
            });
        }

        // Multiview spot passes: one per present spot window, each broadcasting its
        // casters across the window's `SPOT_MULTIVIEW_VIEWS` spot layers (a window
        // of the shared `shadow_spot_array` depth array). `@builtin(view_index)`
        // selects the spot; the window's spot VPs come from its sub-range of the
        // spot VP uniform. All passes target windows of the same array, declared at
        // its full `MAX_SPOT_SHADOWS` layer count so they share one physical
        // texture.
        for &window_index in &spot_windows {
            let base_layer = window_index * SPOT_MULTIVIEW_VIEWS;
            let pass_name = format!("shadow_spot_window_{window_index}");
            graph.add_pass(&pass_name, move |b| {
                acacia_render3d::depend_on_skinned_deformation(b);
                b.write_depth_array_window(
                    "shadow_spot_array",
                    acacia_gpu::api::TextureFormat::Depth32Float,
                    spot_array_resolution,
                    MAX_SPOT_SHADOWS,
                    base_layer,
                    SPOT_MULTIVIEW_VIEWS,
                );
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(shadow_pipeline) = world.get_resource::<ShadowDepthPipelineRes>()
                    else {
                        return;
                    };
                    let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                        return;
                    };
                    let Some(spot_pipeline) = shadow_pipeline.spot_pipeline.as_ref() else {
                        return;
                    };
                    if draw_lists_empty(&draw_lists) {
                        return;
                    }

                    let indirect_args = indirect_args_buffer(world, res);
                    let Ok(spot_vp_buf) = res.buffers.get(shadow_pipeline.spot_vp_buffer) else {
                        return;
                    };

                    // Bind this window's `SPOT_MULTIVIEW_VIEWS`-VP sub-range. The
                    // offset is a multiple of the uniform-offset alignment (the
                    // stride is padded to it); the bound size is exactly the window
                    // of matrices.
                    let stride = shadow_pipeline.spot_vp_stride;
                    let vp_bytes =
                        (SPOT_MULTIVIEW_VIEWS as u64) * std::mem::size_of::<[[f32; 4]; 4]>() as u64;
                    let Ok(spot_vp_bg) =
                        res.gpu
                            .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                                label: Some("shadow_spot_vp"),
                                layout: &shadow_pipeline.spot_vp_bg_layout,
                                entries: &[acacia_gpu::api::BindGroupEntry {
                                    binding: 0,
                                    resource: acacia_gpu::api::BindingResource::Buffer(
                                        acacia_gpu::api::BufferBinding {
                                            buffer: spot_vp_buf,
                                            offset: window_index as u64 * stride,
                                            size: acacia_gpu::api::BufferSize::new(vp_bytes),
                                        },
                                    ),
                                }],
                            })
                    else {
                        tracing::warn!("failed to create spot shadow bind group");
                        return;
                    };

                    let pass = ctx.pass();
                    pass.set_pipeline(spot_pipeline);
                    let res_f = spot_array_resolution as f32;
                    pass.set_viewport(0.0, 0.0, res_f, res_f, 0.0, 1.0);
                    pass.set_scissor_rect(0, 0, spot_array_resolution, spot_array_resolution);
                    pass.set_bind_group(0, &spot_vp_bg, &[]);
                    // One draw per caster, broadcast across the window's spot layers.
                    draw_shadow_casters(
                        pass,
                        &draw_lists,
                        res,
                        indirect_args,
                        (
                            spot_pipeline,
                            shadow_pipeline.static_spot_pipeline.as_ref().unwrap(),
                        ),
                    );
                });
            });
        }

        // 2D atlas pass: always produced (the lit pipeline binds `shadow_atlas`).
        // In the multiview path it carries only local (point/spot) tiles; in the
        // fallback path it also carries the directional cascade tiles.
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

                // On the cube path, point faces render into `shadow_point_cubes`,
                // and on the spot-array path spots render into `shadow_spot_array`,
                // so the atlas pass skips each kind whose multiview path is active.
                // Only the fallback kinds remain tiled on the atlas.
                let local_tiles =
                    shadow_state
                        .local_shadows
                        .iter()
                        .filter(|shadow| match shadow.kind {
                            LocalShadowKind::PointFace => !use_point_cube_array,
                            LocalShadowKind::Spot => !use_spot_array,
                        });

                if (cascade_tiles.is_empty() && local_tiles.clone().next().is_none())
                    || draw_lists_empty(&draw_lists)
                {
                    return;
                }

                let pass = ctx.pass();
                pass.set_pipeline(&shadow_pipeline.pipeline);

                let shadow_views = cascade_tiles
                    .iter()
                    .map(|cascade| (cascade.view_proj, cascade.viewport))
                    .chain(local_tiles.map(|shadow| (shadow.view_proj, shadow.viewport)));

                for (vp, viewport) in shadow_views {
                    let [x, y, w, h] = viewport;

                    pass.set_viewport(x as f32, y as f32, w as f32, h as f32, 0.0, 1.0);
                    pass.set_scissor_rect(x, y, w, h);

                    let vp_data = vp.to_cols_array_2d();
                    let vp_bytes = bytemuck::bytes_of(&vp_data);
                    let Ok(vp_buffer) =
                        res.gpu
                            .create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                                label: Some("shadow_cascade_vp"),
                                contents: vp_bytes,
                                usage: acacia_gpu::api::BufferUsages::UNIFORM,
                            })
                    else {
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
fn draw_lists_empty(draw_lists: &DrawLists) -> bool {
    draw_lists.gbuffer.is_empty()
        && draw_lists.unlit.is_empty()
        && draw_lists.lit.is_empty()
        && draw_lists.stylized.is_empty()
        && draw_lists.forward_pbr.is_empty()
}

/// Resolve the GPU-driven indirect draw buffer, if any is bound this frame.
fn indirect_args_buffer<'a>(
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
fn draw_shadow_casters(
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
