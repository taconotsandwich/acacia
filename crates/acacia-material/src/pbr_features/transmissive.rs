use super::*;

/// Forward transmissive PBR pass (KHR_materials_transmission / _volume /
/// _ior). Draws opaque PBR materials whose transmission lobe is active, after
/// the `scene_color_copy` pass has snapshotted the opaque scene, so their
/// fragment shader (`fs_transmissive`) can sample what lies behind the glass.
///
/// Transmission is NOT alpha blending: these draws keep opaque depth
/// semantics (depth-test + depth-write on, no blend state) and are collected
/// into their own `DrawLists::transmissive` list, never the transparent one.
/// Ordering is edge-driven: the `scene_color_ready` buffer read places this
/// pass after the snapshot, and the `hdr` write appends it to the writer
/// chain after the skybox (the snapshot's source), before the transparent
/// pass.
pub struct ForwardTransmissiveFeature;

impl RenderFeature for ForwardTransmissiveFeature {
    fn id(&self) -> &'static str {
        "acacia::forward_transmissive"
    }

    fn name(&self) -> &str {
        "Forward Transmissive"
    }

    fn description(&self) -> &str {
        "Forward pass for transmissive PBR materials sampling the scene-color snapshot"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Depth("depth".into()),
            PipelineSlot::Buffer(SCENE_COLOR_READY.into()),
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

        graph.add_pass("forward_transmissive", |b| {
            acacia_render3d::depend_on_skinned_deformation(b);
            b.write_color("hdr", hdr_format);
            // Same read-not-write depth reasoning as forward_opaque_pbr: the
            // read edge yields a writable depth attachment (LoadOp::Load +
            // StoreOp::Store) without forming a second-writer cycle, so the
            // transmissive pipeline's depth_write draws test against all
            // opaque geometry and record their own depth for later passes.
            b.read_depth("depth");
            // Ordering token from scene_color_copy: guarantees the snapshot
            // of the pre-transmissive hdr is complete before this pass
            // overwrites hdr.
            b.read_buffer(SCENE_COLOR_READY);
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(pipeline_res) = world.get_resource::<PbrPipelineRes>() else {
                    tracing::warn!("forward_transmissive: PbrPipelineRes missing");
                    return;
                };
                let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                    tracing::warn!("forward_transmissive: CameraUniformBuffer missing");
                    return;
                };
                let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                    tracing::warn!("forward_transmissive: DrawLists missing");
                    return;
                };
                if draw_lists.transmissive.is_empty() {
                    return;
                }
                let Some(scene_color) = world.get_resource::<SceneColorTarget>() else {
                    tracing::warn!("forward_transmissive: SceneColorTarget missing");
                    return;
                };
                let Some(light_buffer) = world.get_resource::<LightBuffer3D>() else {
                    tracing::warn!("forward_transmissive: LightBuffer3D missing");
                    return;
                };
                let Some(instance_buffer) = world.get_resource::<InstanceGpuBuffer>() else {
                    tracing::warn!("forward_transmissive: InstanceGpuBuffer missing");
                    return;
                };
                let indirect_args = if res.gpu.supports_multi_draw_indirect() {
                    world
                        .get_resource::<IndirectDrawBuffer>()
                        .and_then(|indirect| indirect.gpu_buffer())
                        .and_then(|handle| res.buffers.get(handle).ok())
                } else {
                    None
                };

                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    tracing::warn!("forward_transmissive: camera bind group lookup failed");
                    return;
                };
                let Ok(light_bg) = res.bind_groups.get_group(light_buffer.bind_group) else {
                    tracing::warn!("forward_transmissive: light bind group lookup failed");
                    return;
                };
                let Ok(instance_bg) = res.bind_groups.get_group(instance_buffer.bind_group) else {
                    tracing::warn!("forward_transmissive: instance bind group lookup failed");
                    return;
                };

                let pass = ctx.pass();
                // Transmissive layout: the forward (lit) groups plus the
                // scene-color snapshot at 5. Camera (0), lights (1), instances
                // (4), and the snapshot (5) are constant across the list;
                // model (2) and material (3) vary per draw.
                pass.set_bind_group(0, camera_bg, &[]);
                pass.set_bind_group(1, light_bg, &[]);
                pass.set_bind_group(4, instance_bg, &[]);
                pass.set_bind_group(5, &scene_color.fragment_bind_group, &[]);

                // Opaque depth semantics render order-independently (no
                // back-to-front reversal). Rebind the pipeline only across a
                // crossfade / cull-mode boundary.
                let mut current_pipeline: Option<*const acacia_gpu::api::RenderPipeline> = None;
                for cmd in &draw_lists.transmissive {
                    if !cmd
                        .material_passes
                        .contains(MaterialPassMask::FORWARD_TRANSMISSIVE)
                    {
                        continue;
                    }

                    let target_pipeline =
                        pipeline_res.forward_transmissive_pipeline(cmd.crossfade, cmd.double_sided);
                    let target_ptr = target_pipeline as *const acacia_gpu::api::RenderPipeline;
                    if current_pipeline != Some(target_ptr) {
                        pass.set_pipeline(target_pipeline);
                        current_pipeline = Some(target_ptr);
                    }

                    let Ok(model_bg) = res.bind_groups.get_group(cmd.model_bind_group) else {
                        continue;
                    };
                    pass.set_bind_group(2, model_bg, &[]);

                    let Some(material_bind_group) =
                        cmd.material_bind_group_for(MaterialPassMask::FORWARD_TRANSMISSIVE)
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
