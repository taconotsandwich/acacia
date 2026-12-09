use super::*;

impl OpaqueUnlitFeature {
    pub(super) fn build_unlit_forward(graph: &mut RenderGraph, world: &World) {
        let target_settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let hdr_format = target_settings.hdr_format;
        let depth_format = target_settings.depth_format;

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

        let scene = graph.scene_color().to_owned();
        let ssr_attempt = acacia_post::SsrTemporalState::producer_attempt(
            world,
            graph,
            acacia_post::ssr_temporal::SsrProducer::OpaqueUnlit,
        );
        graph.add_pass("unlit_forward", |b| {
            acacia_render3d::depend_on_skinned_deformation(b);
            b.write_color(&scene, hdr_format);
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
            let lighting = LightingInputs::read(b);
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
                let indirect_args = if res.gpu.supports_multi_draw_indirect() {
                    world
                        .get_resource::<IndirectDrawBuffer>()
                        .and_then(|indirect| indirect.gpu_buffer())
                        .and_then(|handle| res.buffers.get(handle).ok())
                } else {
                    None
                };
                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    tracing::warn!("unlit_forward: camera bind group lookup failed");
                    return;
                };
                let lit_light_bg = lighting.bind(world, res, LightingVariant::Lights);
                let mut all_draws_encoded = Self::forward_inputs_complete(
                    &draw_lists,
                    lit_pipeline.is_some(),
                    stylized_pipeline.is_some(),
                    lit_light_bg.is_some(),
                );
                let mut gpu_encoded = !gpu_driven;
                let mut lit_gpu_encoded = world
                    .get_resource::<crate::gpu_driven_lit::LitGpuDrivenState>()
                    .is_none();

                if gpu_driven {
                    // Live routing keeps ineligible commands for the legacy loop.
                    let coexist_state = world.get_resource::<crate::gpu_driven_unlit::UnlitGpuDrivenState>();
                    let Ok(encoded) = super::gpu_driven::draw_gpu_driven_unlit(
                        ctx,
                        world,
                        res,
                        &pipeline_res,
                        &draw_lists,
                        camera_bg,
                    ) else {
                        return;
                    };
                    gpu_encoded = encoded;
                    // Standalone GPU-driven lists must not be drawn a second time.
                    if coexist_state.is_none() && !draw_lists.unlit.iter().any(|cmd| cmd.instances.is_some()) {
                        Self::record_ssr_completion(
                            ssr_attempt.as_deref(),
                            all_draws_encoded && gpu_encoded && lit_gpu_encoded,
                        );
                        return;
                    }
                }

                let Some(instances) = crate::pbr_features::instance_table_group(world, res) else {
                    tracing::warn!("unlit_forward: instance table bind group missing");
                    return;
                };
                // Sub-pass 1: opaque + cutoff (front-to-back). On the coexistence
                // path this iterates only the ineligible leftover unlit commands
                // (the producer removed the eligible ones, drawn GPU-driven
                // above); on the pure-legacy path it iterates every unlit command.
                // Either way it re-sets its own pipeline (`current_pipeline` starts
                // `None`) and re-binds groups 0/1/4 here, 2 per pipeline and 3
                // per command, so any bind state left by the GPU-driven draw is
                // fully overwritten.
                {
                    let pass = ctx.pass();
                    pass.set_bind_group(0, camera_bg, &[]);
                    pass.set_bind_group(1, &pipeline_res.empty_bg, &[]);
                    // Without the live coexistence state the GPU-driven draw
                    // covered every entity command.
                    let static_only = super::unlit_forward_static_only(gpu_driven, world);
                    all_draws_encoded &= super::forward_draws::draw_unlit_commands(
                        pass,
                        res,
                        &pipeline_res,
                        &draw_lists.unlit,
                        instances,
                        indirect_args,
                        static_only,
                    );

                    if let (Some(lit_pipeline), Some(light_bg)) = (lit_pipeline, lit_light_bg.as_ref()) {
                        // GPU-driven LIT branch (slice 5). When the lit producer
                        // published `LitGpuDrivenState` this frame, the eligible
                        // lit opaque/cutoff draws were batched and removed from
                        // `draw_lists.lit`; draw them here in ONE bindless
                        // `multi_draw_indexed_indirect` (each instance sampling
                        // its own albedo + per-material params, incl. shininess,
                        // from the group-3 bindless array), then fall through to
                        // the legacy lit loop below for the ineligible leftovers,
                        // in the SAME render pass. Active only when the
                        // bindless lit pipeline compiled + the cull
                        // buffers resolve. Absent the state, this whole block is
                        // skipped and the legacy lit loop draws every lit command.
                        let lit_state = world.get_resource::<crate::gpu_driven_lit::LitGpuDrivenState>();
                        if lit_state.is_some() {
                            let Ok(encoded) = super::gpu_driven::draw_gpu_driven_lit(
                                pass,
                                world,
                                res,
                                &lit_pipeline,
                                camera_bg,
                                light_bg,
                            ) else {
                                return;
                            };
                            lit_gpu_encoded = encoded;
                        }

                        pass.set_bind_group(0, camera_bg, &[]);
                        pass.set_bind_group(1, light_bg, &[]);
                        all_draws_encoded &= super::forward_draws::draw_lit_commands(
                            pass,
                            res,
                            &lit_pipeline,
                            &draw_lists.lit,
                            instances,
                            indirect_args,
                        );
                    }

                    if let (Some(stylized_pipeline), Some(light_bg)) = (stylized_pipeline, lit_light_bg.as_ref()) {
                        pass.set_bind_group(0, camera_bg, &[]);
                        pass.set_bind_group(1, light_bg, &[]);
                        all_draws_encoded &= super::forward_draws::draw_stylized_commands(
                            pass,
                            res,
                            &stylized_pipeline,
                            &draw_lists.stylized,
                            instances,
                            indirect_args,
                        );
                    }

                    if let Some(light_bg) = lit_light_bg.as_ref() {
                        for command in &draw_lists.authored_opaque {
                            all_draws_encoded &= super::project_material::draw_authored_command(
                                pass,
                                command,
                                res,
                                camera_bg,
                                light_bg,
                                instances,
                                indirect_args,
                            );
                        }
                    }
                }
                Self::record_ssr_completion(
                    ssr_attempt.as_deref(),
                    all_draws_encoded && gpu_encoded && lit_gpu_encoded,
                );
            });
        });
    }
}
