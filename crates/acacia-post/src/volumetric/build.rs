macro_rules! volumetric_build {
    () => {
    fn build(&self, graph: &mut RenderGraph, world: &World) {
        // The fog lands in the lit scene, so it needs the lights, `hdr` and
        // the depth each pixel sees.
        if !["light_buffer", "hdr", "depth"]
            .into_iter()
            .all(|name| graph.has_resource(name))
        {
            return;
        }

        let grid_x = self.config.grid_size.x;
        let grid_y = self.config.grid_size.y;
        let grid_z = self.config.grid_size.z;
        if grid_x == 0 || grid_y == 0 || grid_z == 0 {
            tracing::warn!("volumetric: grid size {grid_x}x{grid_y}x{grid_z} is empty, no fog");
            return;
        }

        let vw = graph.viewport_width();
        let vh = graph.viewport_height();
        let density = self.config.density;
        let scattering = self.config.scattering;
        let absorption = self.config.absorption;
        let grid_cells = u64::from(grid_x) * u64::from(grid_y) * u64::from(grid_z);
        let buffer_size = grid_cells * BYTES_PER_CELL;
        let shader_packages = Arc::new(VolumetricShaderPackages::from_world(world));

        // Forward+ clustered light lists. When all three cluster resources are
        // present we restrict local (point/spot) lights per froxel to its
        // cluster's list; otherwise we fall back to the flat light-buffer loop.
        // All three must exist together (the clustering pass produces them as a
        // unit).
        let clustered = graph.has_resource("forward_plus_clusters")
            && graph.has_resource("forward_plus_light_indices")
            && graph.has_resource("forward_plus_params");

        // Pass 0 (clustered only): copy `forward_plus_params` (storage) into a
        // uniform-capable buffer. The clustered scatter shader already binds
        // four storage buffers (light_buffer, froxel_grid, clusters,
        // light_indices) which is the device's downlevel limit, so the params
        // must come through a uniform binding rather than a fifth storage
        // buffer.
        if clustered {
            let cluster_shaders = Arc::clone(&shader_packages);
            graph.add_compute_pass("volumetric_cluster_params", |b| {
                b.read_buffer("forward_plus_params");
                b.write_buffer(
                    "volumetric_cluster_params",
                    acacia_gpu::BufferUsages::STORAGE
                        | acacia_gpu::BufferUsages::UNIFORM
                        | acacia_gpu::BufferUsages::COPY_DST,
                    FORWARD_PLUS_PARAMS_BYTES,
                );
                b.set_compute_execute(move |ctx, res| {
                    let Some(src) = res
                        .resource_names
                        .get("forward_plus_params")
                        .and_then(|&id| res.allocations.buffer_handle(id))
                        .and_then(|h| res.buffers.get(h).ok())
                    else {
                        tracing::warn!("volumetric_cluster_params: source params unavailable");
                        return;
                    };
                    let Some(dst) = res
                        .resource_names
                        .get("volumetric_cluster_params")
                        .and_then(|&id| res.allocations.buffer_handle(id))
                        .and_then(|h| res.buffers.get(h).ok())
                    else {
                        tracing::warn!("volumetric_cluster_params: dest params unavailable");
                        return;
                    };

                    let device = res.gpu;
                    let Ok(layout) =
                        device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                            label: Some("volumetric_cluster_params_bgl"),
                            entries: &[
                                BindGroupLayoutEntry {
                                    binding: 0,
                                    visibility: ShaderStages::COMPUTE,
                                    ty: BindingType::Buffer {
                                        ty: BufferBindingType::Storage { read_only: true },
                                        has_dynamic_offset: false,
                                        min_binding_size: None,
                                    },
                                    count: None,
                                },
                                BindGroupLayoutEntry {
                                    binding: 1,
                                    visibility: ShaderStages::COMPUTE,
                                    ty: BindingType::Buffer {
                                        ty: BufferBindingType::Storage { read_only: false },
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
                        label: Some("volumetric_cluster_params_bg"),
                        layout: &layout,
                        entries: &[
                            BindGroupEntry {
                                binding: 0,
                                resource: src.as_entire_binding(),
                            },
                            BindGroupEntry {
                                binding: 1,
                                resource: dst.as_entire_binding(),
                            },
                        ],
                    }) else {
                        return;
                    };
                    let Ok(pipeline_layout) =
                        device.create_pipeline_layout(&PipelineLayoutDescriptor {
                            label: Some("volumetric_cluster_params_layout"),
                            bind_group_layouts: &[Some(&layout)],
                            immediate_size: 0,
                        })
                    else {
                        return;
                    };
                    let Some(cluster_package) = cluster_shaders.cluster_params.as_ref() else {
                        return;
                    };
                    let Ok(shader) = device.create_shader_module(&ShaderModuleDescriptor {
                        label: Some("volumetric_cluster_params_shader"),
                        package: cluster_package,
                    }) else {
                        return;
                    };
                    let Ok(pipeline) =
                        device.create_compute_pipeline(&ComputePipelineDescriptor {
                            label: Some("volumetric_cluster_params_pipeline"),
                            layout: Some(&pipeline_layout),
                            module: &shader,
                            entry_point: Some("cs_main"),
                            compilation_options: PipelineCompilationOptions::default(),
                            cache: None,
                        })
                    else {
                        return;
                    };
                    let pass = ctx.pass();
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(1, 1, 1);
                });
            });
        }

        // Pass 1: Scatter – write light contributions into froxel grid.
        let scatter_shaders = Arc::clone(&shader_packages);
        let scatter_params = self.scatter_params.clone();
        let no_shadow_uniforms = self.no_shadow_uniforms.clone();
        graph.add_compute_pass("volumetric_scatter", |b| {
            b.read_buffer("light_buffer");
            // Optional: a shadow atlas produced by the shadow-CSM pass. When
            // present we sample it per froxel cell to produce real god-ray
            // silhouettes; otherwise the pass falls back to an unconditional
            // accumulation (the shader's `shadow_enabled` flag is 0.0).
            let has_shadow_atlas = b.has_resource("shadow_atlas");
            if has_shadow_atlas {
                b.read("shadow_atlas");
            }
            if clustered {
                b.read_buffer("volumetric_cluster_params");
                b.read_buffer("forward_plus_clusters");
                b.read_buffer("forward_plus_light_indices");
            }
            b.write_buffer("froxel_grid", acacia_gpu::BufferUsages::STORAGE, buffer_size);
            b.set_compute_execute_with_world(move |ctx, world, res| {
                let Some(&lb_id) = res.resource_names.get("light_buffer") else {
                    tracing::warn!("volumetric_scatter: light_buffer resource not found");
                    return;
                };
                let Some(&fg_id) = res.resource_names.get("froxel_grid") else {
                    tracing::warn!("volumetric_scatter: froxel_grid resource not found");
                    return;
                };
                let Some(lb_handle) = res.allocations.buffer_handle(lb_id) else {
                    tracing::warn!("volumetric_scatter: light_buffer handle missing");
                    return;
                };
                let Some(fg_handle) = res.allocations.buffer_handle(fg_id) else {
                    tracing::warn!("volumetric_scatter: froxel_grid handle missing");
                    return;
                };
                let Ok(light_buffer) = res.buffers.get(lb_handle) else {
                    tracing::warn!("volumetric_scatter: light buffer lookup failed");
                    return;
                };
                let Ok(froxel_buffer) = res.buffers.get(fg_handle) else {
                    tracing::warn!("volumetric_scatter: froxel buffer lookup failed");
                    return;
                };

                // Resolve the Forward+ cluster buffers when the build step wired
                // them in. If any handle is missing at runtime (e.g. the
                // clustering pass did not execute) we drop back to the flat path
                // so the shader variant, layout and bind group stay consistent.
                // `params` is the uniform copy produced by the
                // `volumetric_cluster_params` prepass (bound as a uniform);
                // `clusters` and `indices` are the Forward+ storage buffers.
                let cluster_buffers: Option<(&Buffer, &Buffer, &Buffer)> =
                    if clustered {
                        let fp_params = res
                            .resource_names
                            .get("volumetric_cluster_params")
                            .and_then(|&id| res.allocations.buffer_handle(id))
                            .and_then(|h| res.buffers.get(h).ok());
                        let fp_clusters = res
                            .resource_names
                            .get("forward_plus_clusters")
                            .and_then(|&id| res.allocations.buffer_handle(id))
                            .and_then(|h| res.buffers.get(h).ok());
                        let fp_indices = res
                            .resource_names
                            .get("forward_plus_light_indices")
                            .and_then(|&id| res.allocations.buffer_handle(id))
                            .and_then(|h| res.buffers.get(h).ok());
                        match (fp_params, fp_clusters, fp_indices) {
                            (Some(p), Some(c), Some(i)) => Some((p, c, i)),
                            _ => {
                                tracing::warn!(
                                    "volumetric_scatter: cluster buffers wired but unavailable; \
                                     falling back to flat light loop"
                                );
                                None
                            }
                        }
                    } else {
                        None
                    };
                let clustered_active = cluster_buffers.is_some();

                let device = res.gpu;
                let (proj, near, far) = active_camera_projection(world);
                let inv_proj = proj.inverse();
                let view = active_camera_view(world);
                let inv_view = view.inverse();

                // Resolve the shadow atlas + shadow uniform buffer. Both must
                // be available to enable shadow sampling; otherwise we bind a
                // 1×1 dummy depth texture + a zeroed uniform buffer so the
                // shader pipeline layout stays constant, and we flag
                // `shadow_enabled = 0.0` so the shader skips the comparison.
                let shadow_atlas_view = if has_shadow_atlas {
                    res.resource_names
                        .get("shadow_atlas")
                        .and_then(|&id| res.allocations.texture_handle(id))
                        .and_then(|handle| res.textures.view(handle).ok())
                } else {
                    None
                };
                let shadow_uniform_handle = world
                    .get_resource::<ShadowUniformBuffer>()
                    .map(|res| res.buffer);
                let shadow_uniform_buffer =
                    shadow_uniform_handle.and_then(|handle| res.buffers.get(handle).ok());

                let shadow_enabled = shadow_atlas_view.is_some() && shadow_uniform_buffer.is_some();

                let params = VolumetricParamsGpu {
                    froxel: FroxelParamsGpu {
                        grid_size: UVec3::new(grid_x, grid_y, grid_z),
                        near,
                        far,
                        inv_proj,
                        viewport_size: Vec2::new(vw as f32, vh as f32),
                        _padding: Vec2::ZERO,
                    },
                    inv_view,
                    density,
                    scattering,
                    absorption,
                    shadow_enabled: if shadow_enabled { 1.0 } else { 0.0 },
                };
                let Ok(params_buffer) = scatter_params.write(device, &params.encode(), |buffer, bytes| {
                    ctx.write_buffer(buffer, 0, bytes);
                }) else {
                    return;
                };

                // 1×1 depth fallback texture and zeroed shadow uniforms so the
                // bind group layout is invariant across the lit/unlit cases.
                let Ok(dummy_depth_texture) = device.create_texture(&TextureDescriptor {
                    label: Some("volumetric_scatter_dummy_shadow"),
                    size: Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: acacia_gpu::TextureFormat::Depth32Float,
                    usage: TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                }) else {
                    return;
                };
                let dummy_depth_view =
                    dummy_depth_texture.create_view(&TextureViewDescriptor::default());
                let no_shadow = [0u8; SHADOW_UNIFORMS_BYTES];
                let written = no_shadow_uniforms.write(device, &no_shadow, |buffer, bytes| {
                    ctx.write_buffer(buffer, 0, bytes);
                });
                let Ok(dummy_shadow_uniforms) = written else {
                    return;
                };
                let Ok(shadow_sampler) = device.create_sampler(&SamplerDescriptor {
                    label: Some("volumetric_scatter_shadow_sampler"),
                    compare: Some(CompareFunction::LessEqual),
                    mag_filter: FilterMode::Linear,
                    min_filter: FilterMode::Linear,
                    ..Default::default()
                }) else {
                    return;
                };

                let atlas_view_ref = shadow_atlas_view.unwrap_or(&dummy_depth_view);
                let shadow_uniform_binding = match shadow_uniform_buffer {
                    Some(buf) => buf.as_entire_binding(),
                    None => dummy_shadow_uniforms.as_entire_binding(),
                };

                // Base bindings 0..5 (params, lights, froxel grid, shadow atlas,
                // shadow sampler, shadow uniforms). Bindings 6..8 (Forward+
                // cluster buffers) are appended only for the clustered variant so
                // the layout matches the compiled shader exactly.
                let storage_read = BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                };
                let mut layout_entries = vec![
                    // binding 0: VolumetricParams uniform
                    BindGroupLayoutEntry {
                        binding: 0,
                        visibility: ShaderStages::COMPUTE,
                        ty: BindingType::Buffer {
                            ty: BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    // binding 1: LightBuffer3D storage (read)
                    BindGroupLayoutEntry {
                        binding: 1,
                        visibility: ShaderStages::COMPUTE,
                        ty: storage_read,
                        count: None,
                    },
                    // binding 2: froxel_grid storage (read_write)
                    BindGroupLayoutEntry {
                        binding: 2,
                        visibility: ShaderStages::COMPUTE,
                        ty: BindingType::Buffer {
                            ty: BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    // binding 3: shadow_atlas depth texture
                    BindGroupLayoutEntry {
                        binding: 3,
                        visibility: ShaderStages::COMPUTE,
                        ty: BindingType::Texture {
                            sample_type: TextureSampleType::Depth,
                            view_dimension: TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 4: shadow_sampler (comparison)
                    BindGroupLayoutEntry {
                        binding: 4,
                        visibility: ShaderStages::COMPUTE,
                        ty: BindingType::Sampler(SamplerBindingType::Comparison),
                        count: None,
                    },
                    // binding 5: shadow_uniforms (matches `ShadowBuffer`)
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
                ];
                if clustered_active {
                    // binding 6: forward_plus_params (uniform copy from prepass)
                    layout_entries.push(BindGroupLayoutEntry {
                        binding: 6,
                        visibility: ShaderStages::COMPUTE,
                        ty: BindingType::Buffer {
                            ty: BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    });
                    // bindings 7/8: forward_plus_clusters / light_indices (storage)
                    for binding in 7u32..=8 {
                        layout_entries.push(BindGroupLayoutEntry {
                            binding,
                            visibility: ShaderStages::COMPUTE,
                            ty: storage_read,
                            count: None,
                        });
                    }
                }
                let Ok(bind_group_layout) =
                    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                        label: Some("volumetric_scatter_bgl"),
                        entries: &layout_entries,
                    })
                else {
                    return;
                };

                let mut bind_group_entries = vec![
                    BindGroupEntry {
                        binding: 0,
                        resource: params_buffer.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: light_buffer.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: froxel_buffer.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: BindingResource::TextureView(atlas_view_ref),
                    },
                    BindGroupEntry {
                        binding: 4,
                        resource: BindingResource::Sampler(&shadow_sampler),
                    },
                    BindGroupEntry {
                        binding: 5,
                        resource: shadow_uniform_binding,
                    },
                ];
                if let Some((fp_params, fp_clusters, fp_indices)) = cluster_buffers {
                    bind_group_entries.push(BindGroupEntry {
                        binding: 6,
                        resource: fp_params.as_entire_binding(),
                    });
                    bind_group_entries.push(BindGroupEntry {
                        binding: 7,
                        resource: fp_clusters.as_entire_binding(),
                    });
                    bind_group_entries.push(BindGroupEntry {
                        binding: 8,
                        resource: fp_indices.as_entire_binding(),
                    });
                }
                let Ok(bind_group) = device.create_bind_group(&BindGroupDescriptor {
                    label: Some("volumetric_scatter_bg"),
                    layout: &bind_group_layout,
                    entries: &bind_group_entries,
                }) else {
                    return;
                };

                let Ok(pipeline_layout) =
                    device.create_pipeline_layout(&PipelineLayoutDescriptor {
                        label: Some("volumetric_scatter_layout"),
                        bind_group_layouts: &[Some(&bind_group_layout)],
                        immediate_size: 0,
                    })
                else {
                    return;
                };

                let Some(scatter_package) = scatter_shaders.scatter(clustered_active) else {
                    return;
                };
                let Ok(shader_module) = device.create_shader_module(&ShaderModuleDescriptor {
                    label: Some("volumetric_scatter_shader"),
                    package: scatter_package,
                }) else {
                    return;
                };

                let Ok(pipeline) = device.create_compute_pipeline(&ComputePipelineDescriptor {
                    label: Some("volumetric_scatter_pipeline"),
                    layout: Some(&pipeline_layout),
                    module: &shader_module,
                    entry_point: Some("cs_main"),
                    compilation_options: PipelineCompilationOptions::default(),
                    cache: None,
                }) else {
                    return;
                };

                let wg_x = grid_x.div_ceil(4);
                let wg_y = grid_y.div_ceil(4);
                let wg_z = grid_z.div_ceil(4);

                let pass = ctx.pass();
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(wg_x, wg_y, wg_z);

                tracing::trace!(
                    "volumetric_scatter: dispatched {wg_x}x{wg_y}x{wg_z} workgroups \
                     ({grid_x}x{grid_y}x{grid_z} froxels)"
                );
            });
        });

        add_volumetric_integrate_pass(
            graph,
            [grid_x, grid_y, grid_z],
            [vw, vh],
            Arc::clone(&shader_packages),
            self.integrate_params.clone(),
        );
        let hdr_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .hdr_format;
        add_volumetric_apply_pass(
            graph,
            [grid_x, grid_y, grid_z],
            hdr_format,
            Arc::clone(&self.apply),
            shader_packages,
        );
    }
    };
}
