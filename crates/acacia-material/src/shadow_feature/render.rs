use acacia_core::{SettingBlock, SettingSchema};
use acacia_render::RenderPassEvent;
use acacia_render::config::FeatureSettingError;
use std::sync::Arc;

use crate::opaque_batches::compact::{ShadowCullScope, add_shadow_compaction_pass};
use crate::opaque_batches::draw::CompactBufferIds;

use super::*;

pub(super) fn cascade_multiview_settings(config: &ShadowConfig, multiview_view_count: u32) -> (u32, bool, u32) {
    let cascade_count = config.cascade_count.clamp(1, MAX_CASCADES as u32);
    let use_multiview = config.cascade_count >= 1 && multiview_view_count >= cascade_count;
    let cascade_resolution = cascade_array_resolution(config, cascade_count);
    (cascade_count, use_multiview, cascade_resolution)
}

pub(super) fn cascade_cull_views(state: Option<&ShadowState>) -> Vec<Mat4> {
    state
        .map(|shadow_state| shadow_state.cascades.iter().map(|cascade| cascade.view_proj).collect())
        .unwrap_or_default()
}

/// Directional cascades per output and persistent local shadow maps per frame.
pub struct AcaciaShadowFeature;

impl AcaciaRenderFeature for AcaciaShadowFeature {
    fn id(&self) -> &'static str {
        super::settings::SHADOW
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Shadows)
    }

    fn order(&self) -> i32 {
        0
    }

    fn name(&self) -> &str {
        "Shadow Maps"
    }

    fn description(&self) -> &str {
        "Shadow map depth passes for directional, point, and spot lights"
    }

    fn add_frame_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            super::local_passes::build_frame(graph, world);
        });
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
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
            let (cascade_count, use_multiview, cascade_resolution) =
                cascade_multiview_settings(&config, multiview_view_count);

            if let Some(maps) = world.get_resource::<LocalShadowMaps>() {
                maps.import(graph);
            }

            let caster_plan = world
                .get_resource::<ShadowCasters>()
                .and_then(|casters| casters.plan_for(world.get_resource::<GpuDevice>().as_deref()));
            let cascade_views = cascade_cull_views(world.get_resource::<ShadowState>().as_deref());

            // Multiview cascade pass: one draw broadcast across all cascade layers of
            // the `shadow_cascades` depth array, each layer receiving its cascade's
            // view-projection via `@builtin(view_index)`.
            if use_multiview {
                let cascade_cull = caster_plan.as_ref().filter(|_| !cascade_views.is_empty()).map(|plan| {
                    let names = add_shadow_compaction_pass(
                        graph,
                        "cascades",
                        Arc::clone(plan),
                        &cascade_views,
                        ShadowCullScope::Output,
                        0,
                    );
                    (Arc::clone(plan), names)
                });
                graph.add_pass("shadow_cascades", move |b| {
                    acacia_render3d::depend_on_skinned_deformation(b);
                    b.write_depth_array(
                        "shadow_cascades",
                        acacia_rhi::TextureFormat::Depth32Float,
                        cascade_resolution,
                        cascade_count,
                    );
                    b.clear_depth_attachment();
                    b.set_multiview(cascade_count);
                    let cascade_cull_ids = cascade_cull.as_ref().map(|(plan, (indirect_name, compacted_name))| {
                        (
                            Arc::clone(plan),
                            CompactBufferIds {
                                indirect: b.read_buffer(indirect_name),
                                compacted: b.read_buffer(compacted_name),
                            },
                        )
                    });
                    b.set_execute_with_world(move |ctx, world, res| {
                        let Some(shadow_state) = world.get_resource::<ShadowState>() else {
                            return;
                        };
                        let Some(shadow_pipeline) = world.get_resource::<ShadowDepthPipelineRes>() else {
                            return;
                        };
                        let Some((plan, cull_ids)) = cascade_cull_ids.as_ref() else {
                            return;
                        };
                        let Some((cascade_pipeline, cascade_two_sided)) = shadow_pipeline.pipelines_for(
                            res.gpu,
                            pipeline::ShadowPipelineVariant::CascadeMultiview,
                            shadow_state.directional_bias,
                            false,
                        ) else {
                            return;
                        };
                        if shadow_state.cascades.is_empty() {
                            return;
                        }

                        let Ok(cascade_vp_buf) = res.buffers.get(shadow_pipeline.cascade_vp_buffer) else {
                            return;
                        };
                        let Ok(cascade_vp_bg) = res.gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("shadow_cascade_vp_array"),
                            layout: &shadow_pipeline.cascade_vp_bg_layout,
                            entries: &[acacia_gpu::api::BindGroupEntry {
                                binding: 0,
                                resource: cascade_vp_buf.as_entire_binding(),
                            }],
                        }) else {
                            tracing::warn!("failed to create cascade shadow bind group");
                            return;
                        };

                        let pass = ctx.pass();
                        // The whole array layer is the cascade; viewport spans it.
                        let res_f = cascade_resolution as f32;
                        pass.set_viewport(0.0, 0.0, res_f, res_f, 0.0, 1.0);
                        pass.set_scissor_rect(0, 0, cascade_resolution, cascade_resolution);
                        pass.set_bind_group(0, &cascade_vp_bg, &[]);
                        draw_culled_shadow_casters(
                            pass,
                            res,
                            &cascade_pipeline,
                            &cascade_two_sided,
                            &shadow_pipeline,
                            plan,
                            *cull_ids,
                        );
                    });
                });
            }

            // 2D atlas pass: always produced (the lit pipeline binds `shadow_atlas`).
            // It carries directional cascade tiles when multiview is unavailable.
            let tile_culls: Vec<(String, String)> = if use_multiview {
                Vec::new()
            } else if let Some(plan) = caster_plan.as_ref().filter(|_| !cascade_views.is_empty()) {
                cascade_views
                    .iter()
                    .enumerate()
                    .map(|(tile, &view_proj)| {
                        add_shadow_compaction_pass(
                            graph,
                            &format!("atlas_{tile}"),
                            Arc::clone(plan),
                            &[view_proj],
                            ShadowCullScope::Output,
                            tile,
                        )
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let plan_for_atlas = caster_plan;
            graph.add_pass("shadow_csm", move |b| {
                acacia_render3d::depend_on_skinned_deformation(b);
                b.write_depth_region(
                    "shadow_atlas",
                    acacia_rhi::TextureFormat::Depth32Float,
                    acacia_rhi::Extent3d {
                        width: atlas_size,
                        height: atlas_size,
                        depth_or_array_layers: 1,
                    },
                );
                b.clear_depth_attachment();
                let tile_cull_ids: Vec<CompactBufferIds> = tile_culls
                    .iter()
                    .map(|(indirect_name, compacted_name)| CompactBufferIds {
                        indirect: b.read_buffer(indirect_name),
                        compacted: b.read_buffer(compacted_name),
                    })
                    .collect();
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(shadow_state) = world.get_resource::<ShadowState>() else {
                        return;
                    };
                    let Some(shadow_pipeline) = world.get_resource::<ShadowDepthPipelineRes>() else {
                        return;
                    };
                    let Some(plan) = plan_for_atlas.as_ref() else {
                        return;
                    };

                    // Cascades only tile the atlas in the fallback (non-multiview)
                    // path; otherwise they live in the `shadow_cascades` array.
                    let cascade_tiles: &[CascadeData] = if use_multiview { &[] } else { &shadow_state.cascades };

                    if cascade_tiles.is_empty() {
                        return;
                    }

                    let Some((depth_pipeline, two_sided_pipeline)) = shadow_pipeline.pipelines_for(
                        res.gpu,
                        pipeline::ShadowPipelineVariant::Single,
                        shadow_state.directional_bias,
                        false,
                    ) else {
                        return;
                    };

                    let pass = ctx.pass();

                    let shadow_views = cascade_tiles
                        .iter()
                        .map(|cascade| (cascade.view_proj, cascade.viewport));

                    for (tile, (vp, viewport)) in shadow_views.enumerate() {
                        let Some(&cull_ids) = tile_cull_ids.get(tile) else {
                            continue;
                        };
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

                        let Ok(light_vp_bg) = res.gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("shadow_light_vp"),
                            layout: &shadow_pipeline.light_vp_bg_layout,
                            entries: &[acacia_gpu::api::BindGroupEntry {
                                binding: 0,
                                resource: vp_buffer.as_entire_binding(),
                            }],
                        }) else {
                            tracing::warn!("failed to create shadow view-projection bind group");
                            continue;
                        };

                        pass.set_bind_group(0, &light_vp_bg, &[]);
                        draw_culled_shadow_casters(
                            pass,
                            res,
                            &depth_pipeline,
                            &two_sided_pipeline,
                            &shadow_pipeline,
                            plan,
                            cull_ids,
                        );
                    }
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaShadowFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Depth("shadow_atlas".into())]
    }

    /// The renderer applies the shadow settings to the world, where every
    /// shadow pass reads them; see `apply_shadow_settings`.
    fn settings_schema(&self) -> SettingSchema {
        SettingSchema::clone(super::settings::settings_schema())
    }

    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        super::settings::shadow_config(settings).map(|_| ())
    }

    /// Each output reads its camera's shadow overrides when it is prepared;
    /// see `output_shadow_config`.
    fn handles_camera_override_settings(&self) -> bool {
        true
    }
}
