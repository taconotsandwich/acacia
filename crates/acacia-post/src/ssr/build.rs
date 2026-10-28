macro_rules! ssr_build {
    () => {
        fn build(&self, graph: &mut RenderGraph, world: &World) {
            let vp_width = graph.viewport_width();
            let vp_height = graph.viewport_height();
            let max_steps = self.config.max_steps;
            let thickness = self.config.thickness;
            let max_distance = self.config.max_distance;
            let history_weight = self.config.history_weight;
            let shader_packages = Arc::new(SsrShaderPackages::from_world(world));
            // The temporal state lives in the history of the camera view being
            // rendered; a graph built outside a view has none.
            let (temporal_state, use_temporal) =
                SsrTemporalState::of_view(world, vp_width, vp_height);
            let attempt = SsrTemporalState::attempt(world, graph);
            let source_frame = temporal_state
                .as_ref()
                .and_then(|state| {
                    let history = world.get_resource::<acacia_render::CurrentViewHistory>()?;
                    state.source_frame(&history, vp_width, vp_height)
                })
                .filter(|source| {
                    graph
                        .try_import_texture("ssr_source_previous", source.handle)
                        .is_ok()
                });
            let use_temporal = use_temporal && source_frame.is_some();
            let trace_name = if use_temporal {
                "ssr_trace"
            } else {
                "ssr_result"
            };
            let previous_depth = temporal_state
                .as_ref()
                .and_then(|state| state.previous_depth_texture());
            let current_exposure = attempt.as_ref().map_or(1.0, |attempt| attempt.pre_exposure);
            let exposure_ratio =
                source_frame.map_or(1.0, |source| current_exposure / source.pre_exposure);
            let history_valid =
                source_frame.is_some() && exposure_ratio.is_finite() && exposure_ratio > 0.0;
            if let Some(attempt) = &attempt {
                attempt.require_stages(
                    HIZ_ENCODED
                        | TRACE_ENCODED
                        | HISTORY_ENCODED
                        | if use_temporal { RESOLVE_ENCODED } else { 0 },
                );
            }
            // Shared HiZ layout for the build and trace passes. A degenerate
            // viewport has no levels and uses the shader's linear-march fallback.
            let hiz_levels = ssr_hiz_mip_count(vp_width, vp_height);
            let hiz_buf_size = ssr_hiz_buffer_size(vp_width, vp_height, hiz_levels).max(4);
            // Pass 1: SSR HiZ build — min-depth pyramid from depth_linear. Owned by
            // SSR so HiZ traversal works without the occlusion-culling feature.
            let hiz_shaders = Arc::clone(&shader_packages);
            let hiz_params = self.hiz_params.clone();
            let hiz_attempt = attempt.clone();
            graph.add_compute_pass("ssr_hiz", |b| {
                b.read("depth_linear");
                b.write_buffer(
                    "ssr_hiz_pyramid",
                    acacia_gpu::BufferUsages::STORAGE,
                    hiz_buf_size,
                );
                b.set_compute_execute(move |ctx, res| {
                    if hiz_attempt
                        .as_ref()
                        .is_some_and(|attempt| !attempt.inputs_ready())
                    {
                        return;
                    }
                    if hiz_levels == 0 {
                        if let Some(attempt) = &hiz_attempt {
                            attempt.mark_encoded(HIZ_ENCODED);
                        }
                        return;
                    }
                    let Some(depth_view) = res
                        .resource_names
                        .get("depth_linear")
                        .and_then(|&id| res.allocations.texture_handle(id))
                        .and_then(|h| res.textures.view(h).ok())
                    else {
                        tracing::warn!("ssr_hiz: depth_linear unavailable");
                        return;
                    };
                    let Some(pyramid_buffer) = res
                        .resource_names
                        .get("ssr_hiz_pyramid")
                        .and_then(|&id| res.allocations.buffer_handle(id))
                        .and_then(|h| res.buffers.get(h).ok())
                    else {
                        tracing::warn!("ssr_hiz: ssr_hiz_pyramid buffer not found");
                        return;
                    };
                    let device = res.gpu;
                    let Some(hiz_package) = hiz_shaders.hiz.as_ref() else {
                        return;
                    };
                    let Ok((layout, mip0_pipeline, down_pipeline)) =
                        build_ssr_hiz_pipelines(device, hiz_package)
                    else {
                        return;
                    };
                    let mut bind_groups = Vec::with_capacity(hiz_levels as usize);
                    for level in 0..hiz_levels {
                        let (dst_w, dst_h) = ssr_hiz_mip_dims(vp_width, vp_height, level);
                        let (src_w, src_h) = if level == 0 {
                            (dst_w, dst_h)
                        } else {
                            ssr_hiz_mip_dims(vp_width, vp_height, level - 1)
                        };
                        let params = HiZParamsGpu {
                            src_offset: if level == 0 {
                                0
                            } else {
                                ssr_hiz_mip_offset(vp_width, vp_height, level - 1)
                            },
                            dst_offset: ssr_hiz_mip_offset(vp_width, vp_height, level),
                            src_dims: [src_w, src_h].into(),
                            dst_dims: [dst_w, dst_h].into(),
                        };
                        let stream = hiz_params.get(level as usize);
                        let Ok(params_buffer) =
                            stream.write(device, &params.encode(), |buffer, bytes| {
                                ctx.write_buffer(buffer, 0, bytes);
                            })
                        else {
                            return;
                        };
                        let Ok(bind_group) = device.create_bind_group(&BindGroupDescriptor {
                            label: Some("ssr_hiz_bg"),
                            layout: &layout,
                            entries: &[
                                BindGroupEntry {
                                    binding: 0,
                                    resource: params_buffer.as_entire_binding(),
                                },
                                BindGroupEntry {
                                    binding: 1,
                                    resource: pyramid_buffer.as_entire_binding(),
                                },
                                BindGroupEntry {
                                    binding: 2,
                                    resource: BindingResource::TextureView(depth_view),
                                },
                            ],
                        }) else {
                            return;
                        };
                        bind_groups.push((bind_group, dst_w.div_ceil(8), dst_h.div_ceil(8)));
                    }
                    let pass = ctx.pass();
                    for (level, (bind_group, wg_x, wg_y)) in bind_groups.iter().enumerate() {
                        if level == 0 {
                            pass.set_pipeline(&mip0_pipeline);
                        } else if level == 1 {
                            pass.set_pipeline(&down_pipeline);
                        }
                        pass.set_bind_group(0, bind_group, &[]);
                        pass.dispatch_workgroups(*wg_x, *wg_y, 1);
                    }
                    if let Some(attempt) = &hiz_attempt {
                        attempt.mark_encoded(HIZ_ENCODED);
                    }
                    tracing::trace!("ssr_hiz: built {hiz_levels} mips ({vp_width}x{vp_height})");
                });
            });
            // Pass 2: SSR compute — HiZ traversal to find reflection hits.
            let ssr_cell = Arc::clone(&self.pipelines);
            let ssr_shaders = Arc::clone(&shader_packages);
            let params_stream = self.params.clone();
            let trace_state = temporal_state.clone().filter(|_| !use_temporal);
            let trace_attempt = attempt.clone();
            graph.add_compute_pass("ssr", move |b| {
                b.read("depth_linear");
                b.read("normal");
                b.read("metallic_roughness");
                b.read_buffer("ssr_hiz_pyramid");
                if source_frame.is_some() {
                    b.read("ssr_source_previous");
                }
                b.write_color(trace_name, acacia_gpu::TextureFormat::Rgba16Float);
                b.set_compute_execute(move |ctx, res| {
                    if trace_attempt
                        .as_ref()
                        .is_some_and(|attempt| !attempt.stages_ready(HIZ_ENCODED))
                    {
                        return;
                    }
                    let Some(&depth_id) = res.resource_names.get("depth_linear") else {
                        tracing::warn!("ssr: depth_linear resource not found");
                        return;
                    };
                    let Some(&normal_id) = res.resource_names.get("normal") else {
                        tracing::warn!("ssr: normal resource not found");
                        return;
                    };
                    let Some(&mr_id) = res.resource_names.get("metallic_roughness") else {
                        tracing::warn!("ssr: metallic_roughness resource not found");
                        return;
                    };
                    let Some(&ssr_id) = res.resource_names.get(trace_name) else {
                        tracing::warn!("ssr: ssr_result resource not found");
                        return;
                    };
                    let Some(depth_handle) = res.allocations.texture_handle(depth_id) else {
                        tracing::warn!("ssr: depth_linear texture handle missing");
                        return;
                    };
                    let Some(normal_handle) = res.allocations.texture_handle(normal_id) else {
                        tracing::warn!("ssr: normal texture handle missing");
                        return;
                    };
                    let Some(mr_handle) = res.allocations.texture_handle(mr_id) else {
                        tracing::warn!("ssr: metallic_roughness texture handle missing");
                        return;
                    };
                    let Some(ssr_handle) = res.allocations.texture_handle(ssr_id) else {
                        tracing::warn!("ssr: ssr_result texture handle missing");
                        return;
                    };
                    let Ok(depth_view) = res.textures.view(depth_handle) else {
                        tracing::warn!("ssr: depth_linear texture view failed");
                        return;
                    };
                    let Ok(normal_view) = res.textures.view(normal_handle) else {
                        tracing::warn!("ssr: normal texture view failed");
                        return;
                    };
                    let Ok(mr_view) = res.textures.view(mr_handle) else {
                        tracing::warn!("ssr: metallic_roughness texture view failed");
                        return;
                    };
                    let hdr_view = if let Some(source) = source_frame {
                        let Ok(view) = res.textures.view(source.handle) else {
                            return;
                        };
                        view
                    } else {
                        depth_view
                    };
                    let previous_depth_view = previous_depth
                        .as_ref()
                        .map(|texture| texture.create_view(&TextureViewDescriptor::default()));
                    let previous_depth_view = previous_depth_view.as_ref().unwrap_or(depth_view);
                    let Ok(ssr_view) = res.textures.view(ssr_handle) else {
                        tracing::warn!("ssr: ssr_result texture view failed");
                        return;
                    };
                    // SSR-owned HiZ pyramid (built by the ssr_hiz prepass). Its
                    // level count drives HiZ traversal in the shader; 0 selects the
                    // linear-march fallback. Required by the bind group layout, so
                    // a missing buffer is fatal for this dispatch.
                    let Some(hiz_buffer) = res
                        .resource_names
                        .get("ssr_hiz_pyramid")
                        .and_then(|&id| res.allocations.buffer_handle(id))
                        .and_then(|h| res.buffers.get(h).ok())
                    else {
                        tracing::warn!("ssr: ssr_hiz_pyramid buffer not found");
                        return;
                    };
                    let hiz_mip_count = hiz_levels;
                    let device = res.gpu;
                    let Some(attempt) = trace_attempt.as_ref() else {
                        return;
                    };
                    let Some(camera) = attempt.camera else {
                        return;
                    };
                    let (proj, inv_proj, inv_view, view) =
                        (camera.proj, camera.inv_proj, camera.inv_view, camera.view);
                    let params = SsrParamsGpu {
                        proj,
                        inv_proj,
                        inv_view,
                        view,
                        viewport_size: [vp_width as f32, vp_height as f32].into(),
                        max_steps,
                        thickness,
                        max_distance,
                        prev_view_proj: source_frame
                            .map_or(Mat4::IDENTITY, |source| source.view_proj),
                        inv_prev_view_proj: source_frame
                            .map_or(Mat4::IDENTITY, |source| source.view_proj.inverse()),
                        exposure_ratio,
                        history_valid: u32::from(history_valid),
                        hiz_mip_count,
                    };
                    let Ok(params_buffer) =
                        params_stream.write(device, &params.encode(), |buffer, bytes| {
                            ctx.write_buffer(buffer, 0, bytes);
                        })
                    else {
                        return;
                    };
                    // Build (once) or fetch the cached SSR pipelines. The kernel
                    // variant is the only pipeline determinant, so the bundle is
                    // keyed on the device's f16 support.
                    let supports_f16 = res.gpu.supports_f16();
                    let Some(trace_package) = ssr_shaders.trace(supports_f16) else {
                        return;
                    };
                    let Ok(pipelines) = ssr_cell
                        .get_or_try_build(PostPipelineKey::variant_only(supports_f16), || {
                            SsrPipelines::build(device, trace_package)
                        })
                    else {
                        return;
                    };
                    let Ok(bind_group) = device.create_bind_group(&BindGroupDescriptor {
                        label: Some("ssr_bg"),
                        layout: &pipelines.ssr_layout,
                        entries: &[
                            BindGroupEntry {
                                binding: 0,
                                resource: BindingResource::TextureView(depth_view),
                            },
                            BindGroupEntry {
                                binding: 1,
                                resource: BindingResource::TextureView(normal_view),
                            },
                            BindGroupEntry {
                                binding: 2,
                                resource: BindingResource::TextureView(mr_view),
                            },
                            BindGroupEntry {
                                binding: 3,
                                resource: BindingResource::TextureView(hdr_view),
                            },
                            BindGroupEntry {
                                binding: 4,
                                resource: BindingResource::TextureView(ssr_view),
                            },
                            BindGroupEntry {
                                binding: 5,
                                resource: params_buffer.as_entire_binding(),
                            },
                            BindGroupEntry {
                                binding: 6,
                                resource: BindingResource::TextureView(previous_depth_view),
                            },
                            BindGroupEntry {
                                binding: 8,
                                resource: hiz_buffer.as_entire_binding(),
                            },
                        ],
                    }) else {
                        return;
                    };
                    let wg_x = vp_width.div_ceil(8);
                    let wg_y = vp_height.div_ceil(8);
                    let pass = ctx.pass();
                    pass.set_pipeline(&pipelines.ssr_pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(wg_x, wg_y, 1);
                    if let Some(attempt) = &trace_attempt {
                        attempt.mark_encoded(TRACE_ENCODED);
                    }
                    tracing::trace!(
                        "ssr: dispatched {}x{} workgroups ({}x{} pixels)",
                        wg_x,
                        wg_y,
                        vp_width,
                        vp_height,
                    );
                    // First-frame / post-resize history population. When the view
                    // holds a temporal state but no resolve pass runs (no valid prior
                    // history), `ssr_result` IS the resolved SSR the composite
                    // consumes, so snapshot it here into the persistent history. The
                    // copy writes only the persistent textures, so `ssr_result` (and
                    // thus the snapshot test) stays byte-identical. When the resolve
                    // pass DOES run, it owns the snapshot instead (see below).
                    if let Some(state) = &trace_state {
                        if store_ssr_history(
                            state,
                            device,
                            ctx.pass(),
                            ssr_view,
                            depth_view,
                            attempt.view_proj,
                            vp_width,
                            vp_height,
                            &ssr_shaders,
                        )
                        .is_err()
                        {
                            return;
                        }
                        if let Some(attempt) = &trace_attempt {
                            attempt.record_result(ssr_handle);
                        }
                    }
                });
            });
            // Pass 3: Temporal resolve (only with valid prior-frame history).
            // Reprojects last frame's resolved SSR via camera motion, blends it with
            // this frame's `ssr_result`, and rejects history on disocclusion. Writes
            // a full-res `ssr_result_temporal` that the composite then consumes.
            // Outside a camera view or on its first frame this pass is skipped, so
            // the composite reads `ssr_result` directly.
            if let Some(state) = temporal_state.filter(|_| use_temporal) {
                let temporal_shaders = Arc::clone(&shader_packages);
                let temporal_stream = self.temporal_params.clone();
                let resolve_attempt = attempt.clone();
                graph.add_compute_pass("ssr_temporal", |b| {
                    b.read("ssr_trace");
                    b.read("depth_linear");
                    b.write_color("ssr_result", acacia_gpu::TextureFormat::Rgba16Float);
                    b.set_compute_execute(move |ctx, res| {
                        if resolve_attempt.as_ref().is_some_and(|attempt| {
                            !attempt.stages_ready(HIZ_ENCODED | TRACE_ENCODED)
                        }) {
                            return;
                        }
                        let Some(&ssr_id) = res.resource_names.get("ssr_trace") else {
                            tracing::warn!("ssr_temporal: ssr_result resource not found");
                            return;
                        };
                        let Some(&depth_id) = res.resource_names.get("depth_linear") else {
                            tracing::warn!("ssr_temporal: depth_linear resource not found");
                            return;
                        };
                        let Some(&out_id) = res.resource_names.get("ssr_result") else {
                            tracing::warn!("ssr_temporal: ssr_result_temporal resource not found");
                            return;
                        };
                        let Some(ssr_handle) = res.allocations.texture_handle(ssr_id) else {
                            tracing::warn!("ssr_temporal: ssr_result texture handle missing");
                            return;
                        };
                        let Some(depth_handle) = res.allocations.texture_handle(depth_id) else {
                            tracing::warn!("ssr_temporal: depth_linear texture handle missing");
                            return;
                        };
                        let Some(out_handle) = res.allocations.texture_handle(out_id) else {
                            tracing::warn!(
                                "ssr_temporal: ssr_result_temporal texture handle missing"
                            );
                            return;
                        };
                        let Ok(ssr_view) = res.textures.view(ssr_handle) else {
                            tracing::warn!("ssr_temporal: ssr_result texture view failed");
                            return;
                        };
                        let Ok(depth_view) = res.textures.view(depth_handle) else {
                            tracing::warn!("ssr_temporal: depth_linear texture view failed");
                            return;
                        };
                        let Ok(out_view) = res.textures.view(out_handle) else {
                            tracing::warn!("ssr_temporal: ssr_result_temporal texture view failed");
                            return;
                        };
                        let device = res.gpu;
                        let Ok((ssr_history, prev_depth)) =
                            state.ensure_size(device, vp_width, vp_height)
                        else {
                            return;
                        };
                        let history_view =
                            ssr_history.create_view(&TextureViewDescriptor::default());
                        let prev_depth_view =
                            prev_depth.create_view(&TextureViewDescriptor::default());
                        let Some(attempt) = resolve_attempt.as_ref() else {
                            return;
                        };
                        if attempt.camera.is_none() {
                            return;
                        }
                        let view_proj = attempt.view_proj;
                        let inv_view_proj = view_proj.inverse();
                        let prev_view_proj = state.prev_view_proj();
                        let inv_prev_view_proj = prev_view_proj.inverse();
                        let params = SsrTemporalParamsGpu {
                            view_proj,
                            inv_view_proj,
                            prev_view_proj,
                            inv_prev_view_proj,
                            viewport_size: [vp_width as f32, vp_height as f32].into(),
                            history_weight,
                            depth_reject: DISOCCLUSION_TOLERANCE,
                            exposure_ratio,
                        };
                        let written =
                            temporal_stream.write(device, &params.encode(), |buffer, bytes| {
                                ctx.write_buffer(buffer, 0, bytes);
                            });
                        let Ok(uniform_buffer) = written else {
                            return;
                        };
                        let Ok(bind_group_layout) =
                            device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                                label: Some("ssr_temporal_bgl"),
                                entries: &[
                                    sampled_tex_entry(0),
                                    sampled_tex_entry(1),
                                    sampled_tex_entry(2),
                                    sampled_tex_entry(3),
                                    BindGroupLayoutEntry {
                                        binding: 4,
                                        visibility: ShaderStages::COMPUTE,
                                        ty: BindingType::StorageTexture {
                                            access: StorageTextureAccess::WriteOnly,
                                            format: acacia_gpu::TextureFormat::Rgba16Float,
                                            view_dimension: TextureViewDimension::D2,
                                        },
                                        count: None,
                                    },
                                    BindGroupLayoutEntry {
                                        binding: 5,
                                        visibility: ShaderStages::COMPUTE,
                                        ty: BindingType::Buffer {
                                            ty: BufferBindingType::Uniform,
                                            has_dynamic_offset: false,
                                            min_binding_size: None,
                                        },
                                        count: None,
                                    },
                                ],
                            })
                        else {
                            return;
                        };
                        let Ok(bind_group) = device.create_bind_group(&BindGroupDescriptor {
                            label: Some("ssr_temporal_bg"),
                            layout: &bind_group_layout,
                            entries: &[
                                BindGroupEntry {
                                    binding: 0,
                                    resource: BindingResource::TextureView(ssr_view),
                                },
                                BindGroupEntry {
                                    binding: 1,
                                    resource: BindingResource::TextureView(depth_view),
                                },
                                BindGroupEntry {
                                    binding: 2,
                                    resource: BindingResource::TextureView(&history_view),
                                },
                                BindGroupEntry {
                                    binding: 3,
                                    resource: BindingResource::TextureView(&prev_depth_view),
                                },
                                BindGroupEntry {
                                    binding: 4,
                                    resource: BindingResource::TextureView(&out_view),
                                },
                                BindGroupEntry {
                                    binding: 5,
                                    resource: uniform_buffer.as_entire_binding(),
                                },
                            ],
                        }) else {
                            return;
                        };
                        let Ok(pipeline_layout) =
                            device.create_pipeline_layout(&PipelineLayoutDescriptor {
                                label: Some("ssr_temporal_layout"),
                                bind_group_layouts: &[Some(&bind_group_layout)],
                                immediate_size: 0,
                            })
                        else {
                            return;
                        };
                        let Some(temporal_package) = temporal_shaders.temporal.as_ref() else {
                            return;
                        };
                        let Ok(shader_module) =
                            device.create_shader_module(&ShaderModuleDescriptor {
                                label: Some("ssr_temporal_shader"),
                                package: temporal_package,
                            })
                        else {
                            return;
                        };
                        let Ok(pipeline) =
                            device.create_compute_pipeline(&ComputePipelineDescriptor {
                                label: Some("ssr_temporal_pipeline"),
                                layout: Some(&pipeline_layout),
                                module: &shader_module,
                                entry_point: Some("cs_main"),
                                compilation_options: PipelineCompilationOptions::default(),
                                cache: None,
                            })
                        else {
                            return;
                        };
                        let wg_x = vp_width.div_ceil(8);
                        let wg_y = vp_height.div_ceil(8);
                        let pass = ctx.pass();
                        pass.set_pipeline(&pipeline);
                        pass.set_bind_group(0, &bind_group, &[]);
                        pass.dispatch_workgroups(wg_x, wg_y, 1);
                        if let Some(attempt) = &resolve_attempt {
                            attempt.mark_encoded(RESOLVE_ENCODED);
                        }
                        tracing::trace!(
                            "ssr_temporal: dispatched {}x{} workgroups ({}x{} pixels)",
                            wg_x,
                            wg_y,
                            vp_width,
                            vp_height,
                        );
                        // History population for next frame. This runs AFTER the
                        // resolve dispatch above (which already consumed last frame's
                        // `ssr_history`/`prev_depth`), so it is safe to overwrite them
                        // now: the just-resolved `ssr_result_temporal` (`out_view`)
                        // becomes the new `ssr_history`, and this frame's depth the
                        // new `prev_depth`. Both copies write only the persistent
                        // textures, never `ssr_result_temporal`/`hdr`.
                        if store_ssr_history(
                            &*state,
                            device,
                            ctx.pass(),
                            &out_view,
                            depth_view,
                            view_proj,
                            vp_width,
                            vp_height,
                            &temporal_shaders,
                        )
                        .is_err()
                        {
                            return;
                        }
                        if let Some(attempt) = &resolve_attempt {
                            attempt.record_result(out_handle);
                        }
                    });
                });
            }
        }
    };
}
