fn add_volumetric_integrate_pass(
    graph: &mut RenderGraph,
    grid_size: [u32; 3],
    viewport_size: [u32; 2],
    shaders: Arc<VolumetricShaderPackages>,
) {
    graph.add_compute_pass("volumetric_integrate", |builder| {
        builder.read_buffer("froxel_grid");
        builder.write_color(
            "volumetric_result",
            acacia_gpu::TextureFormat::Rgba16Float,
        );
        builder.set_compute_execute_with_world(move |context, world, resources| {
            let Some(&froxel_id) = resources.resource_names.get("froxel_grid") else {
                tracing::warn!("volumetric_integrate: froxel_grid resource not found");
                return;
            };
            let Some(&result_id) = resources.resource_names.get("volumetric_result") else {
                tracing::warn!("volumetric_integrate: volumetric_result resource not found");
                return;
            };
            let Some(froxel_handle) = resources.allocations.buffer_handle(froxel_id) else {
                tracing::warn!("volumetric_integrate: froxel_grid handle missing");
                return;
            };
            let Some(result_handle) = resources.allocations.texture_handle(result_id) else {
                tracing::warn!("volumetric_integrate: volumetric_result handle missing");
                return;
            };
            let Ok(froxel_buffer) = resources.buffers.get(froxel_handle) else {
                tracing::warn!("volumetric_integrate: froxel buffer lookup failed");
                return;
            };
            let Ok(result_view) = resources.textures.view(result_handle) else {
                tracing::warn!("volumetric_integrate: volumetric_result view failed");
                return;
            };

            let gpu = resources.gpu;
            let (projection, near, far) = active_camera_projection(world);
            let params = IntegrateParamsGpu {
                froxel: FroxelParamsGpu {
                    grid_size,
                    near,
                    far,
                    _pad0: [0.0; 3],
                    inv_proj: projection.inverse().to_cols_array(),
                    viewport_size: [viewport_size[0] as f32, viewport_size[1] as f32],
                    _padding: [0.0; 2],
                },
            };
            let Ok(params_buffer) = gpu.create_buffer_init(&BufferInitDescriptor {
                label: Some("volumetric_integrate_params"),
                contents: bytemuck::bytes_of(&params),
                usage: acacia_gpu::BufferUsages::UNIFORM | acacia_gpu::BufferUsages::COPY_DST,
            }) else {
                return;
            };
            let Ok(bind_group_layout) =
                gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
                    label: Some("volumetric_integrate_bgl"),
                    entries: &[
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
                        BindGroupLayoutEntry {
                            binding: 1,
                            visibility: ShaderStages::COMPUTE,
                            ty: BindingType::Buffer {
                                ty: BufferBindingType::Storage { read_only: true },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        BindGroupLayoutEntry {
                            binding: 2,
                            visibility: ShaderStages::COMPUTE,
                            ty: BindingType::StorageTexture {
                                access: StorageTextureAccess::WriteOnly,
                                format: acacia_gpu::TextureFormat::Rgba16Float,
                                view_dimension: TextureViewDimension::D2,
                            },
                            count: None,
                        },
                    ],
                })
            else {
                return;
            };
            let Ok(bind_group) = gpu.create_bind_group(&BindGroupDescriptor {
                label: Some("volumetric_integrate_bg"),
                layout: &bind_group_layout,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: params_buffer.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: froxel_buffer.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: BindingResource::TextureView(result_view),
                    },
                ],
            }) else {
                return;
            };
            let Ok(pipeline_layout) = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("volumetric_integrate_layout"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            }) else {
                return;
            };
            let Some(integrate_package) = shaders.integrate.as_ref() else {
                return;
            };
            let Ok(shader_module) = gpu.create_shader_module(&ShaderModuleDescriptor {
                label: Some("volumetric_integrate_shader"),
                package: integrate_package,
            }) else {
                return;
            };
            let Ok(pipeline) = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some("volumetric_integrate_pipeline"),
                layout: Some(&pipeline_layout),
                module: &shader_module,
                entry_point: Some("cs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                cache: None,
            }) else {
                return;
            };

            let workgroups = [viewport_size[0].div_ceil(8), viewport_size[1].div_ceil(8)];
            let pass = context.pass();
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(workgroups[0], workgroups[1], 1);
            tracing::trace!(
                "volumetric_integrate: dispatched {}x{} workgroups ({}x{} pixels)",
                workgroups[0],
                workgroups[1],
                viewport_size[0],
                viewport_size[1],
            );
        });
    });
}
