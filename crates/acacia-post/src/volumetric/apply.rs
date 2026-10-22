/// The fog-apply draw: reads `volumetric_volume` at each pixel's depth and
/// blends it over `hdr` as `hdr * transmittance + inscatter`.
struct VolumetricApplyPipeline {
    layout: BindGroupLayout,
    pipeline: RenderPipeline,
    sampler: Sampler,
}

impl VolumetricApplyPipeline {
    fn build(
        gpu: &GpuDevice,
        package: &ShaderArtifactPackage,
        format: TextureFormat,
        sample_count: u32,
    ) -> Result<Self, GpuError> {
        let texture = |binding, sample_type, view_dimension| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Texture {
                sample_type,
                view_dimension,
                multisampled: false,
            },
            count: None,
        };
        let layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("volumetric_apply_bgl"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(1, TextureSampleType::Depth, TextureViewDimension::D2),
                texture(
                    2,
                    TextureSampleType::Float { filterable: true },
                    TextureViewDimension::D3,
                ),
                BindGroupLayoutEntry {
                    binding: 3,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        })?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("volumetric_apply_layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("volumetric_apply_shader"),
            package,
        })?;
        // hdr * transmittance + inscatter; hdr's alpha is left as it is.
        let targets = [Some(ColorTargetState {
            format,
            blend: Some(BlendState {
                color: BlendComponent {
                    src_factor: BlendFactor::One,
                    dst_factor: BlendFactor::SrcAlpha,
                    operation: BlendOperation::Add,
                },
                alpha: BlendComponent {
                    src_factor: BlendFactor::Zero,
                    dst_factor: BlendFactor::One,
                    operation: BlendOperation::Add,
                },
            }),
            write_mask: ColorWrites::ALL,
        })];
        let pipeline = gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("volumetric_apply_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: MultisampleState {
                count: sample_count,
                ..Default::default()
            },
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &targets,
                compilation_options: PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        })?;
        let sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("volumetric_apply_sampler"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        Ok(Self {
            layout,
            pipeline,
            sampler,
        })
    }
}

/// Fogs `hdr` by the depth each pixel sees. A multisampled `depth` is read
/// through its resolve, so every sample of a pixel takes the fog of the
/// nearest surface the pixel covers.
fn add_volumetric_apply_pass(
    graph: &mut RenderGraph,
    grid_size: [u32; 3],
    hdr_format: TextureFormat,
    pipeline: Arc<PostPipelineCell<VolumetricApplyPipeline>>,
    shaders: Arc<VolumetricShaderPackages>,
) {
    let viewport_size = [graph.viewport_width(), graph.viewport_height()];
    graph.add_pass("volumetric_apply", move |builder| {
        builder.read("depth");
        builder.read("volumetric_volume");
        builder.write_color("hdr", hdr_format);
        builder.set_execute_with_world(move |context, world, resources| {
            let view = |name: &str| {
                let id = resources.resource_names.get(name)?;
                let handle = resources.allocations.texture_handle(*id)?;
                resources.textures.view(handle).ok()
            };
            let (Some(depth_view), Some(volume_view)) = (view("depth"), view("volumetric_volume"))
            else {
                tracing::warn!("volumetric_apply: depth or volumetric_volume missing");
                return;
            };
            // "hdr" is multisampled when a pass that tests the depth writes it
            // too, and the apply must draw at its sample count.
            let Some(hdr) = resources
                .resource_names
                .get("hdr")
                .and_then(|id| resources.allocations.attachment_handle(*id))
            else {
                tracing::warn!("volumetric_apply: hdr attachment missing");
                return;
            };
            let (Ok(format), Ok(sample_count)) = (
                resources.textures.format(hdr),
                resources.textures.sample_count(hdr),
            ) else {
                return;
            };
            let Some(package) = shaders.apply.as_ref() else {
                return;
            };
            let gpu = resources.gpu;
            let Ok(pipeline) = pipeline.get_or_try_build(
                PostPipelineKey {
                    supports_f16: gpu.supports_f16(),
                    target_format: format,
                    sample_count,
                },
                || VolumetricApplyPipeline::build(gpu, package, format, sample_count),
            ) else {
                return;
            };
            let Ok(params) = gpu.create_buffer_init(&BufferInitDescriptor {
                label: Some("volumetric_apply_params"),
                contents: &froxel_params(world, grid_size, viewport_size).encode(),
                usage: acacia_gpu::BufferUsages::UNIFORM,
            }) else {
                return;
            };
            let Ok(bind_group) = gpu.create_bind_group(&BindGroupDescriptor {
                label: Some("volumetric_apply_bg"),
                layout: &pipeline.layout,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: params.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::TextureView(depth_view),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: BindingResource::TextureView(volume_view),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: BindingResource::Sampler(&pipeline.sampler),
                    },
                ],
            }) else {
                return;
            };
            let pass = context.pass();
            pass.set_pipeline(&pipeline.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        });
    });
}
