/// Integrates the froxel grid along each froxel column into
/// `"volumetric_volume"`, a grid-sized Rgba16Float volume whose texel z holds
/// the fog from the eye to the far edge of slice z.
fn add_volumetric_integrate_pass(
    graph: &mut RenderGraph,
    grid_size: [u32; 3],
    viewport_size: [u32; 2],
    shaders: Arc<VolumetricShaderPackages>,
    params_stream: StreamedBuffer,
) {
    graph.add_compute_pass("volumetric_integrate", |builder| {
        builder.read_buffer("froxel_grid");
        builder.write_volume(
            "volumetric_volume",
            acacia_gpu::TextureFormat::Rgba16Float,
            ResourceSizing::Fixed {
                width: grid_size[0],
                height: grid_size[1],
            },
            grid_size[2],
        );
        builder.set_compute_execute_with_world(move |context, world, resources| {
            let Some(&froxel_id) = resources.resource_names.get("froxel_grid") else {
                tracing::warn!("volumetric_integrate: froxel_grid resource not found");
                return;
            };
            let Some(&volume_id) = resources.resource_names.get("volumetric_volume") else {
                tracing::warn!("volumetric_integrate: volumetric_volume resource not found");
                return;
            };
            let Some(froxel_handle) = resources.allocations.buffer_handle(froxel_id) else {
                tracing::warn!("volumetric_integrate: froxel_grid handle missing");
                return;
            };
            let Some(volume_handle) = resources.allocations.texture_handle(volume_id) else {
                tracing::warn!("volumetric_integrate: volumetric_volume handle missing");
                return;
            };
            let Ok(froxel_buffer) = resources.buffers.get(froxel_handle) else {
                tracing::warn!("volumetric_integrate: froxel buffer lookup failed");
                return;
            };
            let Ok(volume_view) = resources.textures.view(volume_handle) else {
                tracing::warn!("volumetric_integrate: volumetric_volume view failed");
                return;
            };

            let gpu = resources.gpu;
            let params = IntegrateParamsGpu {
                froxel: froxel_params(world, grid_size, viewport_size),
                pre_exposure: world
                    .get_resource::<CurrentRenderCameraOutput>()
                    .map_or(1.0, |output| output.pre_exposure),
            };
            let Ok(params_buffer) = params_stream.write(gpu, &params.encode(), |buffer, bytes| {
                context.write_buffer(buffer, 0, bytes);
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
                                view_dimension: TextureViewDimension::D3,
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
                        resource: BindingResource::TextureView(volume_view),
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

            let workgroups = [grid_size[0].div_ceil(8), grid_size[1].div_ceil(8)];
            let pass = context.pass();
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(workgroups[0], workgroups[1], 1);
            tracing::trace!(
                "volumetric_integrate: dispatched {}x{} workgroups ({}x{} froxel columns)",
                workgroups[0],
                workgroups[1],
                grid_size[0],
                grid_size[1],
            );
        });
    });
}
