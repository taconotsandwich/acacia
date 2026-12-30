use std::sync::Arc;

use crate::opaque_batches::OpaqueBatches;
use crate::opaque_batches::compact::{ShadowCullScope, add_shadow_compaction_pass};
use crate::opaque_batches::draw::CompactBufferIds;

use super::*;

fn depth_slope_bias_key(bias: Option<ShadowBias>) -> Option<(u32, u32)> {
    bias.map(|b| (b.depth.to_bits(), b.slope.to_bits()))
}

pub(super) fn classify_spot_windows(local_shadows: &[LocalShadowData]) -> Vec<Option<Option<ShadowBias>>> {
    (0..SPOT_MULTIVIEW_WINDOWS)
        .map(|window| {
            let mut entries = local_shadows
                .iter()
                .filter(|shadow| {
                    shadow.kind == LocalShadowKind::Spot && shadow.spot_array_index / SPOT_MULTIVIEW_VIEWS == window
                })
                .map(|shadow| shadow.bias);
            let first = entries.next()?;
            let first_bias_key = depth_slope_bias_key(first);
            entries
                .all(|bias| depth_slope_bias_key(bias) == first_bias_key)
                .then_some(first)
        })
        .collect()
}

pub(super) fn uses_multiview_spot_window(window_uniform: bool, spot_multiview: bool) -> bool {
    spot_multiview && window_uniform
}

pub(super) fn point_cube_views(local_shadows: &[LocalShadowData], cube_index: u32) -> Vec<Mat4> {
    local_shadows
        .iter()
        .filter(|shadow| shadow.kind == LocalShadowKind::PointFace && shadow.point_cube_index == cube_index)
        .map(|shadow| shadow.view_proj)
        .collect()
}

pub(super) fn spot_window_views(local_shadows: &[LocalShadowData], window_index: u32) -> Vec<Mat4> {
    local_shadows
        .iter()
        .filter(|shadow| {
            shadow.kind == LocalShadowKind::Spot && shadow.spot_array_index / SPOT_MULTIVIEW_VIEWS == window_index
        })
        .map(|shadow| shadow.view_proj)
        .collect()
}

pub(super) fn local_layer_target(shadow: LocalShadowData) -> (&'static str, u32, u32) {
    match shadow.kind {
        LocalShadowKind::PointFace => (
            "shadow_point_cubes",
            POINT_CUBE_ARRAY_LAYERS,
            shadow.point_cube_index * POINT_SHADOW_FACE_COUNT + shadow.face_index,
        ),
        LocalShadowKind::Spot => ("shadow_spot_array", MAX_SPOT_SHADOWS, shadow.spot_array_index),
    }
}

pub(super) fn build_frame(graph: &mut RhiRenderGraph, world: &World) {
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
    let caster_plan = world
        .get_resource::<ShadowCasters>()
        .and_then(|casters| casters.plan_for(world.get_resource::<GpuDevice>().as_deref()));
    let mut next_cull_slot = 0usize;
    let mut point_cube_indices = Vec::new();
    let mut single_layer_cube_masks = [0u8; MAX_POINT_SHADOWS as usize];
    let mut spot_windows = Vec::new();
    // Classify complete windows before emitting any pass. A window whose spots
    // carry distinct depth-pass biases uses single layers so no later multiview
    // clear can overwrite its maps.
    let projected_windows = classify_spot_windows(&state.local_shadows);
    for shadow in &state.local_shadows {
        match shadow.kind {
            LocalShadowKind::PointFace if point_multiview => point_cube_indices.push(shadow.point_cube_index),
            LocalShadowKind::PointFace => {
                if (shadow.point_cube_index as usize) < single_layer_cube_masks.len()
                    && shadow.face_index < POINT_SHADOW_FACE_COUNT
                {
                    single_layer_cube_masks[shadow.point_cube_index as usize] |= 1u8 << shadow.face_index;
                }
                build_layer(graph, *shadow, caster_plan.as_ref(), &mut next_cull_slot);
            }
            LocalShadowKind::Spot
                if uses_multiview_spot_window(
                    projected_windows[(shadow.spot_array_index / SPOT_MULTIVIEW_VIEWS) as usize].is_some(),
                    spot_multiview,
                ) =>
            {
                spot_windows.push(shadow.spot_array_index / SPOT_MULTIVIEW_VIEWS)
            }
            LocalShadowKind::Spot => {
                build_layer(graph, *shadow, caster_plan.as_ref(), &mut next_cull_slot);
            }
        }
    }
    // On single-layer fallback, clear any inactive face of an active cube so a
    // turning area light leaves no stale depth in faces that went behind its plane.
    for (cube_index, &mask) in single_layer_cube_masks.iter().enumerate() {
        if mask == 0 || mask == (1u8 << POINT_SHADOW_FACE_COUNT) - 1 {
            continue;
        }
        for face in 0..POINT_SHADOW_FACE_COUNT {
            if mask & (1u8 << face) == 0 {
                let layer = cube_index as u32 * POINT_SHADOW_FACE_COUNT + face;
                clear_cube_layer(graph, point_cube_resolution, layer);
            }
        }
    }
    point_cube_indices.sort_unstable();
    point_cube_indices.dedup();
    spot_windows.sort_unstable();
    spot_windows.dedup();
    // Multiview point-cube passes: one per shadowed point light, each
    // broadcasting its casters across the light's six cube faces (a window of
    // the shared `shadow_point_cubes` depth cube-array).
    for &cube_index in &point_cube_indices {
        let base_layer = cube_index * POINT_SHADOW_FACE_COUNT;
        let cube_bias = state
            .local_shadows
            .iter()
            .find(|shadow| shadow.kind == LocalShadowKind::PointFace && shadow.point_cube_index == cube_index)
            .and_then(|shadow| shadow.bias);
        let views = point_cube_views(&state.local_shadows, cube_index);
        let cull = caster_plan.as_ref().filter(|_| !views.is_empty()).map(|plan| {
            let slot = next_cull_slot;
            next_cull_slot += 1;
            let names = add_shadow_compaction_pass(
                graph,
                &format!("point_cube_{cube_index}"),
                Arc::clone(plan),
                &views,
                ShadowCullScope::Frame,
                slot,
            );
            (Arc::clone(plan), names)
        });
        let pass_name = format!("shadow_point_cube_{cube_index}");
        graph.add_pass(&pass_name, move |b| {
            acacia_render3d::depend_on_skinned_deformation(b);
            b.write_depth_array_window(
                "shadow_point_cubes",
                acacia_rhi::TextureFormat::Depth32Float,
                point_cube_resolution,
                POINT_CUBE_ARRAY_LAYERS,
                base_layer,
                POINT_SHADOW_FACE_COUNT,
            );
            let cull_ids = cull.as_ref().map(|(plan, (indirect_name, compacted_name))| {
                (
                    Arc::clone(plan),
                    CompactBufferIds {
                        indirect: b.read_buffer(indirect_name),
                        compacted: b.read_buffer(compacted_name),
                    },
                )
            });
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(shadow_pipeline) = world.get_resource::<ShadowDepthPipelineRes>() else {
                    return;
                };
                let Some((plan, cull_ids)) = cull_ids.as_ref() else {
                    return;
                };
                let Some((cube_pipeline, cube_two_sided)) = shadow_pipeline.pipelines_for(
                    res.gpu,
                    pipeline::ShadowPipelineVariant::PointCubeMultiview,
                    cube_bias,
                ) else {
                    return;
                };

                let Ok(cube_vp_buf) = res.buffers.get(shadow_pipeline.point_cube_vp_buffer) else {
                    return;
                };

                // Bind this light's six-face sub-range. The offset is a
                // multiple of the uniform-offset alignment (the stride is
                // padded to it); the bound size is exactly the six matrices.
                let stride = shadow_pipeline.point_cube_vp_stride;
                let vp_bytes = (POINT_SHADOW_FACE_COUNT as u64) * std::mem::size_of::<[[f32; 4]; 4]>() as u64;
                let Ok(cube_vp_bg) = res.gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                    lifetime: acacia_rhi::BindGroupLifetime::Transient,
                    label: Some("shadow_point_cube_vp"),
                    layout: &shadow_pipeline.point_cube_vp_bg_layout,
                    entries: &[acacia_gpu::api::BindGroupEntry {
                        binding: 0,
                        resource: acacia_gpu::api::BindingResource::Buffer(acacia_gpu::api::BufferBinding {
                            buffer: cube_vp_buf,
                            offset: cube_index as u64 * stride,
                            size: {
                                let size = vp_bytes;
                                (size > 0).then_some(size)
                            },
                        }),
                    }],
                }) else {
                    tracing::warn!("failed to create point shadow bind group");
                    return;
                };

                let pass = ctx.pass();
                let res_f = point_cube_resolution as f32;
                pass.set_viewport(0.0, 0.0, res_f, res_f, 0.0, 1.0);
                pass.set_scissor_rect(0, 0, point_cube_resolution, point_cube_resolution);
                pass.set_bind_group(0, &cube_vp_bg, &[]);
                draw_culled_shadow_casters(
                    pass,
                    res,
                    &cube_pipeline,
                    &cube_two_sided,
                    &shadow_pipeline,
                    plan,
                    *cull_ids,
                );
            });
        });
    }

    // Multiview spot passes: one per present spot window, each broadcasting its
    // casters across the window's `SPOT_MULTIVIEW_VIEWS` spot layers.
    for &window_index in &spot_windows {
        let Some(window_bias) = projected_windows[window_index as usize] else {
            continue;
        };
        let base_layer = window_index * SPOT_MULTIVIEW_VIEWS;
        let views = spot_window_views(&state.local_shadows, window_index);
        let cull = caster_plan.as_ref().filter(|_| !views.is_empty()).map(|plan| {
            let slot = next_cull_slot;
            next_cull_slot += 1;
            let names = add_shadow_compaction_pass(
                graph,
                &format!("spot_window_{window_index}"),
                Arc::clone(plan),
                &views,
                ShadowCullScope::Frame,
                slot,
            );
            (Arc::clone(plan), names)
        });
        let pass_name = format!("shadow_spot_window_{window_index}");
        graph.add_pass(&pass_name, move |b| {
            acacia_render3d::depend_on_skinned_deformation(b);
            b.write_depth_array_window(
                "shadow_spot_array",
                acacia_rhi::TextureFormat::Depth32Float,
                spot_array_resolution,
                MAX_SPOT_SHADOWS,
                base_layer,
                SPOT_MULTIVIEW_VIEWS,
            );
            let cull_ids = cull.as_ref().map(|(plan, (indirect_name, compacted_name))| {
                (
                    Arc::clone(plan),
                    CompactBufferIds {
                        indirect: b.read_buffer(indirect_name),
                        compacted: b.read_buffer(compacted_name),
                    },
                )
            });
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(shadow_pipeline) = world.get_resource::<ShadowDepthPipelineRes>() else {
                    return;
                };
                let Some((plan, cull_ids)) = cull_ids.as_ref() else {
                    return;
                };
                let Some((spot_pipeline, spot_two_sided)) =
                    shadow_pipeline.pipelines_for(res.gpu, pipeline::ShadowPipelineVariant::SpotMultiview, window_bias)
                else {
                    return;
                };

                let Ok(spot_vp_buf) = res.buffers.get(shadow_pipeline.spot_vp_buffer) else {
                    return;
                };

                // Bind this window's `SPOT_MULTIVIEW_VIEWS`-VP sub-range. The
                // offset is a multiple of the uniform-offset alignment (the
                // stride is padded to it); the bound size is exactly the window
                // of matrices.
                let stride = shadow_pipeline.spot_vp_stride;
                let vp_bytes = (SPOT_MULTIVIEW_VIEWS as u64) * std::mem::size_of::<[[f32; 4]; 4]>() as u64;
                let Ok(spot_vp_bg) = res.gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                    lifetime: acacia_rhi::BindGroupLifetime::Transient,
                    label: Some("shadow_spot_vp"),
                    layout: &shadow_pipeline.spot_vp_bg_layout,
                    entries: &[acacia_gpu::api::BindGroupEntry {
                        binding: 0,
                        resource: acacia_gpu::api::BindingResource::Buffer(acacia_gpu::api::BufferBinding {
                            buffer: spot_vp_buf,
                            offset: window_index as u64 * stride,
                            size: {
                                let size = vp_bytes;
                                (size > 0).then_some(size)
                            },
                        }),
                    }],
                }) else {
                    tracing::warn!("failed to create spot shadow bind group");
                    return;
                };

                let pass = ctx.pass();
                let res_f = spot_array_resolution as f32;
                pass.set_viewport(0.0, 0.0, res_f, res_f, 0.0, 1.0);
                pass.set_scissor_rect(0, 0, spot_array_resolution, spot_array_resolution);
                pass.set_bind_group(0, &spot_vp_bg, &[]);
                draw_culled_shadow_casters(
                    pass,
                    res,
                    &spot_pipeline,
                    &spot_two_sided,
                    &shadow_pipeline,
                    plan,
                    *cull_ids,
                );
            });
        });
    }
}

fn build_layer(
    graph: &mut RhiRenderGraph,
    shadow: LocalShadowData,
    caster_plan: Option<&Arc<OpaqueBatches>>,
    next_cull_slot: &mut usize,
) {
    let (name, layers, layer) = local_layer_target(shadow);
    let resolution = shadow.viewport[2];
    let pass_key = format!("{name}_layer_{layer}");
    let cull = caster_plan.map(|plan| {
        let slot = *next_cull_slot;
        *next_cull_slot += 1;
        let names = add_shadow_compaction_pass(
            graph,
            &pass_key,
            Arc::clone(plan),
            &[shadow.view_proj],
            ShadowCullScope::Frame,
            slot,
        );
        (Arc::clone(plan), names)
    });
    graph.add_pass(&pass_key, move |builder| {
        acacia_render3d::depend_on_skinned_deformation(builder);
        builder.write_depth_array_layer(name, acacia_rhi::TextureFormat::Depth32Float, resolution, layers, layer);
        let cull_ids = cull.as_ref().map(|(plan, (indirect_name, compacted_name))| {
            (
                Arc::clone(plan),
                CompactBufferIds {
                    indirect: builder.read_buffer(indirect_name),
                    compacted: builder.read_buffer(compacted_name),
                },
            )
        });
        builder.set_execute_with_world(move |ctx, world, res| {
            let Some(pipeline) = world.get_resource::<ShadowDepthPipelineRes>() else {
                return;
            };
            let Some((plan, cull_ids)) = cull_ids.as_ref() else {
                return;
            };
            let matrix = shadow.view_proj.to_cols_array_2d();
            let Ok(buffer) = res.gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                label: Some("local_shadow_layer_vp"),
                contents: bytemuck::bytes_of(&matrix),
                usage: acacia_rhi::BufferUsages::UNIFORM,
            }) else {
                tracing::warn!("failed to create local shadow layer view-projection buffer");
                return;
            };
            let Ok(group) = res.gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                lifetime: acacia_rhi::BindGroupLifetime::Transient,
                label: Some("local_shadow_layer_vp"),
                layout: &pipeline.light_vp_bg_layout,
                entries: &[acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            }) else {
                tracing::warn!("failed to create local shadow layer view-projection bind group");
                return;
            };
            let pass = ctx.pass();
            let variant = match shadow.kind {
                LocalShadowKind::PointFace => pipeline::ShadowPipelineVariant::PointFace,
                LocalShadowKind::Spot => pipeline::ShadowPipelineVariant::Single,
            };
            let Some((depth_pipeline, two_sided_pipeline)) = pipeline.pipelines_for(res.gpu, variant, shadow.bias)
            else {
                return;
            };
            pass.set_viewport(0.0, 0.0, resolution as f32, resolution as f32, 0.0, 1.0);
            pass.set_scissor_rect(0, 0, resolution, resolution);
            pass.set_bind_group(0, &group, &[]);
            draw_culled_shadow_casters(
                pass,
                res,
                &depth_pipeline,
                &two_sided_pipeline,
                &pipeline,
                plan,
                *cull_ids,
            );
        });
    });
}

fn clear_cube_layer(graph: &mut RhiRenderGraph, resolution: u32, layer: u32) {
    let pass_key = format!("clear_shadow_point_cubes_layer_{layer}");
    graph.add_pass(&pass_key, move |builder| {
        builder.write_depth_array_layer(
            "shadow_point_cubes",
            acacia_rhi::TextureFormat::Depth32Float,
            resolution,
            POINT_CUBE_ARRAY_LAYERS,
            layer,
        );
        builder.set_execute_with_world(|_ctx, _world, _res| {});
    });
}
