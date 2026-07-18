macro_rules! ssr_build {
    () => {
    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let vp_width = graph.viewport_width();
        let vp_height = graph.viewport_height();
        let max_steps = self.config.max_steps;
        let thickness = self.config.thickness;
        let max_distance = self.config.max_distance;
        let history_weight = self.config.history_weight;
        let has_state = world.get_resource::<SsrTemporalState>().is_some();
        let use_temporal = world
            .get_resource::<SsrTemporalState>()
            .map(|state| {
                let bs = state.build_state();
                bs.has_history && bs.width == vp_width && bs.height == vp_height
            })
            .unwrap_or(false);
        // Name of the resolved-SSR texture the composite consumes (and that the
        // history copy snapshots for next frame): `ssr_result_temporal` when the
        // temporal resolve runs, otherwise `ssr_result`.
        let resolved_name = if use_temporal {
            "ssr_result_temporal"
        } else {
            "ssr_result"
        };
        // HiZ pyramid layout for this viewport. Shared by the build prepass
        // (which writes it) and the trace pass (which reports its level count
        // to the shader). `levels == 0` only for a degenerate viewport, in
        // which case the trace shader takes the linear-march fallback.
        let hiz_levels = ssr_hiz_mip_count(vp_width, vp_height);
        let hiz_buf_size = ssr_hiz_buffer_size(vp_width, vp_height, hiz_levels).max(4);
        // Pass 1: SSR HiZ build — min-depth pyramid from depth_linear. Owned by
        // SSR so HiZ traversal works without the occlusion-culling feature.
        graph.add_compute_pass("ssr_hiz", |b| {
            b.read("depth_linear");
            b.write_buffer("ssr_hiz_pyramid", wgpu::BufferUsages::STORAGE, hiz_buf_size);
            b.set_compute_execute(move |ctx, res| {
                if hiz_levels == 0 {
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
                let device = res.gpu.device();
                let (layout, mip0_pipeline, down_pipeline) = build_ssr_hiz_pipelines(device);
                let mut bind_groups = Vec::with_capacity(hiz_levels as usize);
                for level in 0..hiz_levels {
                    let (dst_w, dst_h) = ssr_hiz_mip_dims(vp_width, vp_height, level);
                    let (src_w, src_h) = if level == 0 {
                        (dst_w, dst_h)
                    } else {
                        ssr_hiz_mip_dims(vp_width, vp_height, level - 1)
                    };
                    let params = SsrHiZParamsGpu {
                        src_offset: if level == 0 {
                            0
                        } else {
                            ssr_hiz_mip_offset(vp_width, vp_height, level - 1)
                        },
                        dst_offset: ssr_hiz_mip_offset(vp_width, vp_height, level),
                        src_dims: [src_w, src_h],
                        dst_dims: [dst_w, dst_h],
                        _pad: [0; 2],
                    };
                    let params_buffer =
                        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("ssr_hiz_params"),
                            contents: bytemuck::bytes_of(&params),
                            usage: wgpu::BufferUsages::UNIFORM,
                        });
                    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("ssr_hiz_bg"),
                        layout: &layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: params_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: pyramid_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::TextureView(depth_view),
                            },
                        ],
                    });
                    bind_groups.push((bind_group, dst_w.div_ceil(8), dst_h.div_ceil(8)));
                }
                let pass = ctx.wgpu_pass();
                for (level, (bind_group, wg_x, wg_y)) in bind_groups.iter().enumerate() {
                    if level == 0 {
                        pass.set_pipeline(&mip0_pipeline);
                    } else if level == 1 {
                        pass.set_pipeline(&down_pipeline);
                    }
                    pass.set_bind_group(0, bind_group, &[]);
                    pass.dispatch_workgroups(*wg_x, *wg_y, 1);
                }
                tracing::trace!("ssr_hiz: built {hiz_levels} mips ({vp_width}x{vp_height})");
            });
        });
        // Pass 2: SSR compute — HiZ traversal to find reflection hits.
        let ssr_cell = Arc::clone(&self.pipelines);
        graph.add_compute_pass("ssr", move |b| {
            b.read("depth_linear");
            b.read("normal");
            b.read("metallic_roughness");
            b.read_buffer("ssr_hiz_pyramid");
            // Note: hdr is accessed in the execute callback but NOT declared as
            // an explicit graph read.  Declaring it would create a cycle because
            // ssr_composite later overwrites hdr (write_color) which makes
            // ssr_composite the last writer — and the compile step would then
            // add an edge from ssr_composite back to this pass.  Ordering is
            // still correct: ssr_composite's implicit read-dep on hdr guarantees
            // it runs after deferred_lighting, and the ssr_result dependency
            // chains ssr -> ssr_composite.
            b.write_color("ssr_result", wgpu::TextureFormat::Rgba16Float);
            b.set_compute_execute_with_world(move |ctx, world, res| {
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
                let Some(&hdr_id) = res.resource_names.get("hdr") else {
                    tracing::warn!("ssr: hdr resource not found");
                    return;
                };
                let Some(&ssr_id) = res.resource_names.get("ssr_result") else {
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
                let Some(hdr_handle) = res.allocations.texture_handle(hdr_id) else {
                    tracing::warn!("ssr: hdr texture handle missing");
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
                let Ok(hdr_view) = res.textures.view(hdr_handle) else {
                    tracing::warn!("ssr: hdr texture view failed");
                    return;
                };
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
                let device = res.gpu.device();
                let queue = res.gpu.queue();
                let (proj, inv_proj, inv_view, view) = active_camera_view_projection(world);
                // Resolve the env-map cubemap. Priority is:
                //   1. The IBL prefiltered specular cube (mip-mapped,
                //      roughness-driven sampling). This is the
                //      preferred source once IBL is set up.
                //   2. The scene's `Skybox` cubemap (raw, mip 0 only).
                //   3. A neutral-grey 1x1x6 fallback so the shader can
                //      always sample group-0 binding 6.
                let prefilter_res = world.get_resource::<IblPrefilteredEnv>();
                let skybox_state = world
                    .get_resource::<Skybox>()
                    .map(|s| (s.cubemap, s.intensity, s.enabled));
                let mut env_intensity = 1.0_f32;
                let mut env_mip_max = 0.0_f32;
                let fallback_texture;
                let env_view = if let Some(prefilter) = prefilter_res {
                    // Use the IBL prefilter cube directly. Its view
                    // already spans the full mip chain so
                    // `textureSampleLevel(view, sampler, dir, lod)`
                    // picks the right roughness band on the GPU side.
                    if let Some((_, intensity, _)) = skybox_state {
                        env_intensity = intensity;
                    }
                    env_mip_max = (PREFILTER_MIP_COUNT - 1) as f32;
                    prefilter.texture.create_view(&wgpu::TextureViewDescriptor {
                        label: Some("ssr_env_prefilter_view"),
                        dimension: Some(wgpu::TextureViewDimension::Cube),
                        array_layer_count: Some(6),
                        ..Default::default()
                    })
                } else {
                    match skybox_state {
                        Some((handle, intensity, enabled))
                            if enabled
                                && handle != acacia_gpu::TextureHandle::PLACEHOLDER
                                && res.textures.texture(handle).is_ok() =>
                        {
                            env_intensity = intensity;
                            let texture = res.textures.texture(handle).unwrap();
                            texture.create_view(&wgpu::TextureViewDescriptor {
                                label: Some("ssr_env_cubemap_view"),
                                dimension: Some(wgpu::TextureViewDimension::Cube),
                                array_layer_count: Some(6),
                                ..Default::default()
                            })
                        }
                        _ => {
                            fallback_texture = create_default_env_cubemap(device, queue);
                            fallback_texture.create_view(&wgpu::TextureViewDescriptor {
                                label: Some("ssr_env_cubemap_default_view"),
                                dimension: Some(wgpu::TextureViewDimension::Cube),
                                array_layer_count: Some(6),
                                ..Default::default()
                            })
                        }
                    }
                };
                let env_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("ssr_env_sampler"),
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    mipmap_filter: wgpu::MipmapFilterMode::Linear,
                    ..Default::default()
                });
                // Uniform buffer for SSR parameters.
                // WGSL uniform layout rounds struct size to 16-byte alignment:
                // mat4x4 * 4 (256) + vec2 (8) + u32 (4) + f32*3 (12)
                // + u32 hiz_mip_count (4) = 288 bytes.
                let params = SsrParamsGpu {
                    proj: proj.to_cols_array(),
                    inv_proj: inv_proj.to_cols_array(),
                    inv_view: inv_view.to_cols_array(),
                    view: view.to_cols_array(),
                    viewport_size: [vp_width as f32, vp_height as f32],
                    max_steps,
                    thickness,
                    max_distance,
                    env_intensity,
                    env_mip_max,
                    hiz_mip_count,
                };
                let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("ssr_params_buffer"),
                    contents: bytemuck::bytes_of(&params),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });
                // Build (once) or fetch the cached SSR pipelines. The kernel
                // variant is the only pipeline determinant, so the bundle is
                // keyed on the device's f16 support.
                let pipelines = ssr_cell.get_or_build(
                    PostPipelineKey::variant_only(res.gpu.supports_f16()),
                    || SsrPipelines::build(device, res.gpu.supports_f16()),
                );
                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ssr_bg"),
                    layout: &pipelines.ssr_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(depth_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(normal_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(mr_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(hdr_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(ssr_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: params_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::TextureView(&env_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: wgpu::BindingResource::Sampler(&env_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 8,
                            resource: hiz_buffer.as_entire_binding(),
                        },
                    ],
                });
                let wg_x = vp_width.div_ceil(8);
                let wg_y = vp_height.div_ceil(8);
                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipelines.ssr_pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(wg_x, wg_y, 1);
                tracing::trace!(
                    "ssr: dispatched {}x{} workgroups ({}x{} pixels)",
                    wg_x,
                    wg_y,
                    vp_width,
                    vp_height,
                );
                // First-frame / post-resize history population. When the
                // temporal state exists but no resolve pass runs (no valid prior
                // history), `ssr_result` IS the resolved SSR the composite
                // consumes, so snapshot it here into the persistent history. The
                // copy writes only the persistent textures, so `ssr_result` (and
                // thus the snapshot test) stays byte-identical. When the resolve
                // pass DOES run, it owns the snapshot instead (see below).
                if has_state && !use_temporal {
                    if let Some(state) = world.get_resource::<SsrTemporalState>() {
                        store_ssr_history(
                            state,
                            device,
                            ctx.wgpu_pass(),
                            ssr_view,
                            Some(depth_view),
                            proj * view,
                            vp_width,
                            vp_height,
                        );
                    }
                }
            });
        });
        // Pass 3: Temporal resolve (only with valid prior-frame history).
        // Reprojects last frame's resolved SSR via camera motion, blends it with
        // this frame's `ssr_result`, and rejects history on disocclusion. Writes
        // a full-res `ssr_result_temporal` that the composite then consumes. With
        // the resource absent or on the first frame this pass is skipped, so the
        // composite reads `ssr_result` directly.
        if use_temporal {
            graph.add_compute_pass("ssr_temporal", |b| {
                b.read("ssr_result");
                b.read("depth_linear");
                b.write_color("ssr_result_temporal", wgpu::TextureFormat::Rgba16Float);
                b.set_compute_execute_with_world(move |ctx, world, res| {
                    let Some(state) = world.get_resource::<SsrTemporalState>() else {
                        tracing::warn!("ssr_temporal: temporal state missing");
                        return;
                    };
                    let Some(&ssr_id) = res.resource_names.get("ssr_result") else {
                        tracing::warn!("ssr_temporal: ssr_result resource not found");
                        return;
                    };
                    let Some(&depth_id) = res.resource_names.get("depth_linear") else {
                        tracing::warn!("ssr_temporal: depth_linear resource not found");
                        return;
                    };
                    let Some(&out_id) = res.resource_names.get("ssr_result_temporal") else {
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
                        tracing::warn!("ssr_temporal: ssr_result_temporal texture handle missing");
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
                    let device = res.gpu.device();
                    let (ssr_history, prev_depth) = state.ensure_size(device, vp_width, vp_height);
                    let history_view =
                        ssr_history.create_view(&wgpu::TextureViewDescriptor::default());
                    let prev_depth_view =
                        prev_depth.create_view(&wgpu::TextureViewDescriptor::default());
                    let (proj, _inv_proj, _inv_view, view) = active_camera_view_projection(world);
                    let view_proj = proj * view;
                    let inv_view_proj = view_proj.inverse();
                    let prev_view_proj = state.prev_view_proj();
                    let inv_prev_view_proj = prev_view_proj.inverse();
                    let params = SsrTemporalParamsGpu {
                        view_proj: view_proj.to_cols_array(),
                        inv_view_proj: inv_view_proj.to_cols_array(),
                        prev_view_proj: prev_view_proj.to_cols_array(),
                        inv_prev_view_proj: inv_prev_view_proj.to_cols_array(),
                        viewport_size: [vp_width as f32, vp_height as f32],
                        history_weight,
                        depth_reject: DISOCCLUSION_TOLERANCE,
                    };
                    let uniform_buffer =
                        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("ssr_temporal_params_buf"),
                            contents: bytemuck::bytes_of(&params),
                            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        });
                    let bind_group_layout =
                        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                            label: Some("ssr_temporal_bgl"),
                            entries: &[
                                sampled_tex_entry(0),
                                sampled_tex_entry(1),
                                sampled_tex_entry(2),
                                sampled_tex_entry(3),
                                wgpu::BindGroupLayoutEntry {
                                    binding: 4,
                                    visibility: wgpu::ShaderStages::COMPUTE,
                                    ty: wgpu::BindingType::StorageTexture {
                                        access: wgpu::StorageTextureAccess::WriteOnly,
                                        format: wgpu::TextureFormat::Rgba16Float,
                                        view_dimension: wgpu::TextureViewDimension::D2,
                                    },
                                    count: None,
                                },
                                wgpu::BindGroupLayoutEntry {
                                    binding: 5,
                                    visibility: wgpu::ShaderStages::COMPUTE,
                                    ty: wgpu::BindingType::Buffer {
                                        ty: wgpu::BufferBindingType::Uniform,
                                        has_dynamic_offset: false,
                                        min_binding_size: None,
                                    },
                                    count: None,
                                },
                            ],
                        });
                    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("ssr_temporal_bg"),
                        layout: &bind_group_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(ssr_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(depth_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::TextureView(&history_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: wgpu::BindingResource::TextureView(&prev_depth_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: wgpu::BindingResource::TextureView(&out_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 5,
                                resource: uniform_buffer.as_entire_binding(),
                            },
                        ],
                    });
                    let pipeline_layout =
                        device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                            label: Some("ssr_temporal_layout"),
                            bind_group_layouts: &[&bind_group_layout],
                            immediate_size: 0,
                        });
                    let shader_source =
                        include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssr_temporal.wgsl"));
                    let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("ssr_temporal_shader"),
                        source: wgpu::ShaderSource::Wgsl(shader_source.into()),
                    });
                    let pipeline =
                        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                            label: Some("ssr_temporal_pipeline"),
                            layout: Some(&pipeline_layout),
                            module: &shader_module,
                            entry_point: Some("cs_main"),
                            compilation_options: Default::default(),
                            cache: None,
                        });
                    let wg_x = vp_width.div_ceil(8);
                    let wg_y = vp_height.div_ceil(8);
                    let pass = ctx.wgpu_pass();
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(wg_x, wg_y, 1);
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
                    store_ssr_history(
                        state,
                        device,
                        ctx.wgpu_pass(),
                        &out_view,
                        Some(depth_view),
                        view_proj,
                        vp_width,
                        vp_height,
                    );
                });
            });
        }
        // Pass 4: SSR composite — alpha blend the resolved SSR result into HDR.
        // Reads `ssr_result_temporal` when the temporal resolve ran, otherwise
        // `ssr_result`. The composite selects the matching resolved input.
        let composite_cell = Arc::clone(&self.pipelines);
        graph.add_pass("ssr_composite", move |b| {
            b.read(resolved_name);
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
            b.set_execute(move |ctx, res| {
                let Some(&ssr_id) = res.resource_names.get(resolved_name) else {
                    tracing::warn!("ssr_composite: {resolved_name} resource not found");
                    return;
                };
                let Some(ssr_handle) = res.allocations.texture_handle(ssr_id) else {
                    tracing::warn!("ssr_composite: {resolved_name} texture handle missing");
                    return;
                };
                let Ok(ssr_view) = res.textures.view(ssr_handle) else {
                    tracing::warn!("ssr_composite: {resolved_name} texture view failed");
                    return;
                };
                let device = res.gpu.device();
                let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("ssr_composite_sampler"),
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    ..Default::default()
                });
                // Reuse the cached bundle (built by the ssr pass, which runs
                // first in graph order). The composite pipeline has no variable
                // determinant, but it shares this feature's key.
                let pipelines = composite_cell.get_or_build(
                    PostPipelineKey::variant_only(res.gpu.supports_f16()),
                    || SsrPipelines::build(device, res.gpu.supports_f16()),
                );
                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ssr_composite_bg"),
                    layout: &pipelines.composite_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(ssr_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&sampler),
                        },
                    ],
                });
                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipelines.composite_pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);
                tracing::trace!(
                    "ssr_composite: drew fullscreen triangle ({}x{})",
                    vp_width,
                    vp_height,
                );
            });
        });
    }
    };
}
