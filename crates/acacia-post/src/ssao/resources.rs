struct SsaoShaderPackages {
    main_f16: Option<ShaderArtifactPackage>,
    main_f32: Option<ShaderArtifactPackage>,
    blur: Option<ShaderArtifactPackage>,
    temporal: Option<ShaderArtifactPackage>,
    history_copy: Option<ShaderArtifactPackage>,
}

impl SsaoShaderPackages {
    fn from_world(world: &World) -> Self {
        Self {
            main_f16: crate::shader_package::fixed(world, "ssao_f16"),
            main_f32: crate::shader_package::fixed(world, "ssao_f32"),
            blur: crate::shader_package::fixed(world, "ssao_blur"),
            temporal: crate::shader_package::fixed(world, "ssao_temporal"),
            history_copy: crate::shader_package::fixed(world, "ssao_history_copy"),
        }
    }

    fn main(&self, supports_f16: bool) -> Option<&ShaderArtifactPackage> {
        if supports_f16 {
            self.main_f16.as_ref()
        } else {
            self.main_f32.as_ref()
        }
    }
}

/// Build-once GPU pipelines for the SSAO and SSAO-blur compute passes.
///
/// Both pipelines (and their shader modules + bind group layouts) are created on
/// the first frame and reused thereafter; only the per-frame uniform buffer and
/// bind groups are rebuilt each frame. The SSAO kernel selects its `f16`/`f32`
/// variant from the device, so the bundle is keyed on that variant.
struct SsaoPipelines {
    main_layout: BindGroupLayout,
    main_pipeline: ComputePipeline,
    blur_layout: BindGroupLayout,
    blur_pipeline: ComputePipeline,
}

impl SsaoPipelines {
    fn build(
        gpu: &GpuDevice,
        main_package: &ShaderArtifactPackage,
        blur_package: &ShaderArtifactPackage,
    ) -> Result<Self, GpuError> {
        let main_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("ssao_bgl"),
            entries: &[
                // binding 0: depth texture
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: false },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 1: normal texture
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Uint,
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 2: output AO storage texture
                BindGroupLayoutEntry {
                    binding: 2,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::StorageTexture {
                        access: StorageTextureAccess::WriteOnly,
                        format: acacia_gpu::TextureFormat::R32Float,
                        view_dimension: TextureViewDimension::D2,
                    },
                    count: None,
                },
                // binding 3: uniform params
                BindGroupLayoutEntry {
                    binding: 3,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        })?;

        let main_pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("ssao_layout"),
            bind_group_layouts: &[Some(&main_layout)],
            immediate_size: 0,
        })?;

        let main_module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("ssao_shader"),
            package: main_package,
        })?;

        let main_pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("ssao_pipeline"),
            layout: Some(&main_pipeline_layout),
            module: &main_module,
            entry_point: Some("cs_main"),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })?;

        let blur_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("ssao_blur_bgl"),
            entries: &[
                // binding 0: input AO texture
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: false },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 1: output blurred AO storage texture
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::StorageTexture {
                        access: StorageTextureAccess::WriteOnly,
                        format: acacia_gpu::TextureFormat::R32Float,
                        view_dimension: TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        })?;

        let blur_pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("ssao_blur_layout"),
            bind_group_layouts: &[Some(&blur_layout)],
            immediate_size: 0,
        })?;

        let blur_module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("ssao_blur_shader"),
            package: blur_package,
        })?;

        let blur_pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("ssao_blur_pipeline"),
            layout: Some(&blur_pipeline_layout),
            module: &blur_module,
            entry_point: Some("cs_main"),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })?;

        Ok(Self {
            main_layout,
            main_pipeline,
            blur_layout,
            blur_pipeline,
        })
    }
}

fn ssao_pipelines(
    cell: &PostPipelineCell<SsaoPipelines>,
    gpu: &GpuDevice,
    packages: &SsaoShaderPackages,
) -> Result<Arc<SsaoPipelines>, String> {
    let main = packages
        .main(gpu.supports_f16())
        .ok_or_else(|| "baked SSAO shader package is missing".to_string())?;
    let blur = packages
        .blur
        .as_ref()
        .ok_or_else(|| "baked SSAO blur shader package is missing".to_string())?;
    cell.get_or_try_build(
        PostPipelineKey::variant_only(gpu.supports_f16(), gpu.id()),
        || SsaoPipelines::build(gpu, main, blur),
    )
    .map_err(|error| error.to_string())
}

struct SsaoComputePipeline {
    layout: BindGroupLayout,
    pipeline: ComputePipeline,
}

impl SsaoComputePipeline {
    fn build(
        gpu: &GpuDevice,
        layout: BindGroupLayout,
        package: &ShaderArtifactPackage,
        label: &str,
    ) -> Result<Self, GpuError> {
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some(&format!("{label}_layout")),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })?;
        let shader_module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some(&format!("{label}_shader")),
            package,
        })?;
        let pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some(&format!("{label}_pipeline")),
            layout: Some(&pipeline_layout),
            module: &shader_module,
            entry_point: Some("cs_main"),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })?;
        Ok(Self { layout, pipeline })
    }
}

fn ssao_temporal_pipeline(
    cell: &PostPipelineCell<SsaoComputePipeline>,
    gpu: &GpuDevice,
    package: &ShaderArtifactPackage,
) -> Result<Arc<SsaoComputePipeline>, GpuError> {
    cell.get_or_try_build(
        PostPipelineKey::variant_only(gpu.supports_f16(), gpu.id()),
        || {
            let layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some("ssao_temporal_bgl"),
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
                            format: acacia_gpu::TextureFormat::R32Float,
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
            })?;
            SsaoComputePipeline::build(gpu, layout, package, "ssao_temporal")
        },
    )
}

fn ssao_history_copy_pipeline(
    cell: &PostPipelineCell<SsaoComputePipeline>,
    gpu: &GpuDevice,
    package: &ShaderArtifactPackage,
) -> Result<Arc<SsaoComputePipeline>, GpuError> {
    cell.get_or_try_build(
        PostPipelineKey::variant_only(gpu.supports_f16(), gpu.id()),
        || {
            let layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some("ssao_history_copy_bgl"),
                entries: &[
                    sampled_tex_entry(0),
                    BindGroupLayoutEntry {
                        binding: 1,
                        visibility: ShaderStages::COMPUTE,
                        ty: BindingType::StorageTexture {
                            access: StorageTextureAccess::WriteOnly,
                            format: acacia_gpu::TextureFormat::R32Float,
                            view_dimension: TextureViewDimension::D2,
                        },
                        count: None,
                    },
                ],
            })?;
            SsaoComputePipeline::build(gpu, layout, package, "ssao_history_copy")
        },
    )
}

fn active_camera_projection(world: &World) -> (Mat4, Mat4, Mat4) {
    let (proj, view) = render_camera3d(world)
        .map(|(_, camera, transform)| (camera.projection_matrix(), camera.view_matrix(&transform)))
        .unwrap_or((Mat4::IDENTITY, Mat4::IDENTITY));
    (proj, proj.inverse(), view)
}

/// A non-filtering `Float` `texture_2d` bind-group-layout entry at `binding`,
/// for the four sampled inputs of the temporal-resolve pass.
fn sampled_tex_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: false },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

/// Record a dispatch that copies an `R32Float` `src` view into an `R32Float`
/// `dst` storage view of the same `(width, height)` onto the supplied compute
/// pass.
///
/// Used to populate the persistent SSAO history textures (resolved AO ->
/// `ao_history`, current depth -> `prev_depth`). The copy writes only the
/// persistent destination, so folding it into the existing `ssao` / `ssao_blur`
/// passes never perturbs `ao` or `ao_blurred`. Reuses `ssao_history_copy.wgsl`.
fn run_r32_copy(
    gpu: &GpuDevice,
    pass: &mut ComputePass<'_>,
    src: &TextureView,
    dst: &TextureView,
    width: u32,
    height: u32,
    pipeline: &SsaoComputePipeline,
) -> Result<(), GpuError> {
    let bind_group = gpu.create_bind_group(&BindGroupDescriptor {
        label: Some("ssao_history_copy_bg"),
        layout: &pipeline.layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(src),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(dst),
            },
        ],
    })?;

    pass.set_pipeline(&pipeline.pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    Ok(())
}
