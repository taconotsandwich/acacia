use super::*;

pub(super) fn build_frame(graph: &mut RenderGraph, world: &World) {
    let Some(maps) = world.get_resource::<LocalShadowMaps>() else {
        return;
    };
    if !maps.import(graph) {
        return;
    }
    let Some(state) = world.get_resource::<ShadowState>() else {
        return;
    };
    let config = world
        .get_resource::<ShadowConfig>()
        .map(|config| config.clone())
        .unwrap_or_default();
    let pipeline = world.get_resource::<ShadowDepthPipelineRes>();
    let point_multiview = pipeline
        .as_ref()
        .is_some_and(|pipeline| pipeline.point_cube_pipeline.is_some());
    let spot_multiview = pipeline
        .as_ref()
        .is_some_and(|pipeline| pipeline.spot_pipeline.is_some());
    let point_cube_resolution = point_cube_resolution(&config);
    let spot_array_resolution = spot_array_resolution(&config);
    let mut point_cube_indices = Vec::new();
    let mut spot_windows = Vec::new();
    // Classify complete windows before emitting any pass. A mixed window
    // uses layers only, so no later multiview clear can overwrite its maps.
    let projected_kinds: Vec<_> = (0..SPOT_MULTIVIEW_WINDOWS)
        .map(|window| {
            let mut kinds = state
                .local_shadows
                .iter()
                .filter(|shadow| {
                    matches!(shadow.kind, LocalShadowKind::Spot | LocalShadowKind::Area)
                        && shadow.spot_array_index / SPOT_MULTIVIEW_VIEWS == window
                })
                .map(|shadow| shadow.kind);
            let first = kinds.next()?;
            kinds.all(|kind| kind == first).then_some(first)
        })
        .collect();
    for shadow in &state.local_shadows {
        match shadow.kind {
            LocalShadowKind::PointFace if point_multiview => {
                point_cube_indices.push(shadow.point_cube_index)
            }
            LocalShadowKind::Spot | LocalShadowKind::Area
                if spot_multiview
                    && projected_kinds
                        [(shadow.spot_array_index / SPOT_MULTIVIEW_VIEWS) as usize]
                        .is_some()
                    && (shadow.kind == LocalShadowKind::Spot
                        || pipeline
                            .as_ref()
                            .is_some_and(|pipeline| pipeline.area_spot_pipeline.is_some())) =>
            {
                spot_windows.push(shadow.spot_array_index / SPOT_MULTIVIEW_VIEWS)
            }
            _ => build_layer(graph, *shadow),
        }
    }
    point_cube_indices.sort_unstable();
    point_cube_indices.dedup();
    spot_windows.sort_unstable();
    spot_windows.dedup();
    // Multiview point-cube passes: one per shadowed point light, each
    // broadcasting its casters across the light's six cube faces (a window of
    // the shared `shadow_point_cubes` depth cube-array). `@builtin(view_index)`
    // selects the face; the six face VPs come from the light's sub-range of
    // the point-cube VP uniform. All passes target windows of the same array,
    // declared at its full `POINT_CUBE_ARRAY_LAYERS` layer count so they share
    // one physical texture.
    for &cube_index in &point_cube_indices {
        let base_layer = cube_index * POINT_SHADOW_FACE_COUNT;
        let views: Vec<_> = state
            .local_shadows
            .iter()
            .filter(|shadow| {
                shadow.kind == LocalShadowKind::PointFace && shadow.point_cube_index == cube_index
            })
            .map(|shadow| shadow.view_proj)
            .collect();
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
                let Some(shadow_pipeline) = world.get_resource::<ShadowDepthPipelineRes>() else {
                    return;
                };
                let Some(casters) = world.get_resource::<ShadowCasters>() else {
                    return;
                };
                let Some(cube_pipeline) = shadow_pipeline.point_cube_pipeline.as_ref() else {
                    return;
                };
                if casters.is_empty() {
                    return;
                }

                let Ok(cube_vp_buf) = res.buffers.get(shadow_pipeline.point_cube_vp_buffer) else {
                    return;
                };

                // Bind this light's six-face sub-range. The offset is a
                // multiple of the uniform-offset alignment (the stride is
                // padded to it); the bound size is exactly the six matrices.
                let stride = shadow_pipeline.point_cube_vp_stride;
                let vp_bytes =
                    (POINT_SHADOW_FACE_COUNT as u64) * std::mem::size_of::<[[f32; 4]; 4]>() as u64;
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
                    &casters,
                    res,
                    (
                        cube_pipeline,
                        shadow_pipeline.static_point_cube_pipeline.as_ref().unwrap(),
                    ),
                    views.iter().copied(),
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
        let Some(kind) = projected_kinds[window_index as usize] else {
            continue;
        };
        let base_layer = window_index * SPOT_MULTIVIEW_VIEWS;
        let views: Vec<_> = state
            .local_shadows
            .iter()
            .filter(|shadow| {
                matches!(shadow.kind, LocalShadowKind::Spot | LocalShadowKind::Area)
                    && shadow.spot_array_index / SPOT_MULTIVIEW_VIEWS == window_index
            })
            .map(|shadow| shadow.view_proj)
            .collect();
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
                let Some(shadow_pipeline) = world.get_resource::<ShadowDepthPipelineRes>() else {
                    return;
                };
                let Some(casters) = world.get_resource::<ShadowCasters>() else {
                    return;
                };
                let pair = if kind == LocalShadowKind::Area {
                    (
                        shadow_pipeline.area_spot_pipeline.as_ref(),
                        shadow_pipeline.static_area_spot_pipeline.as_ref(),
                    )
                } else {
                    (
                        shadow_pipeline.spot_pipeline.as_ref(),
                        shadow_pipeline.static_spot_pipeline.as_ref(),
                    )
                };
                let (Some(spot_pipeline), Some(static_spot_pipeline)) = pair else {
                    return;
                };
                if casters.is_empty() {
                    return;
                }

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
                    &casters,
                    res,
                    (spot_pipeline, static_spot_pipeline),
                    views.iter().copied(),
                );
            });
        });
    }
}

fn build_layer(graph: &mut RenderGraph, shadow: LocalShadowData) {
    let (name, layers, layer) = match shadow.kind {
        LocalShadowKind::PointFace => (
            "shadow_point_cubes",
            POINT_CUBE_ARRAY_LAYERS,
            shadow.point_cube_index * POINT_SHADOW_FACE_COUNT + shadow.face_index,
        ),
        LocalShadowKind::Spot | LocalShadowKind::Area => (
            "shadow_spot_array",
            MAX_SPOT_SHADOWS,
            shadow.spot_array_index,
        ),
    };
    let resolution = shadow.viewport[2];
    graph.add_pass(&format!("{name}_layer_{layer}"), move |builder| {
        acacia_render3d::depend_on_skinned_deformation(builder);
        builder.write_depth_array_layer(
            name,
            acacia_gpu::TextureFormat::Depth32Float,
            resolution,
            layers,
            layer,
        );
        builder.set_execute_with_world(move |ctx, world, res| {
            let Some(pipeline) = world.get_resource::<ShadowDepthPipelineRes>() else {
                return;
            };
            let Some(casters) = world.get_resource::<ShadowCasters>() else {
                return;
            };
            if casters.is_empty() {
                return;
            }
            let matrix = shadow.view_proj.to_cols_array_2d();
            let Ok(buffer) = res
                .gpu
                .create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                    label: Some("local_shadow_layer_vp"),
                    contents: bytemuck::bytes_of(&matrix),
                    usage: acacia_gpu::BufferUsages::UNIFORM,
                })
            else {
                tracing::warn!("failed to create local shadow layer view-projection buffer");
                return;
            };
            let Ok(group) = res
                .gpu
                .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                    label: Some("local_shadow_layer_vp"),
                    layout: &pipeline.light_vp_bg_layout,
                    entries: &[acacia_gpu::api::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }],
                })
            else {
                tracing::warn!("failed to create local shadow layer view-projection bind group");
                return;
            };
            let pass = ctx.pass();
            let pair = if shadow.kind == LocalShadowKind::Area {
                (&pipeline.area_pipeline, &pipeline.static_area_pipeline)
            } else {
                (&pipeline.pipeline, &pipeline.static_pipeline)
            };
            pass.set_pipeline(pair.0);
            pass.set_viewport(0.0, 0.0, resolution as f32, resolution as f32, 0.0, 1.0);
            pass.set_scissor_rect(0, 0, resolution, resolution);
            pass.set_bind_group(0, &group, &[]);
            draw_shadow_casters(pass, &casters, res, pair, [shadow.view_proj]);
        });
    });
}
