struct SsrShaderPackages {
    trace_f16: Option<ShaderArtifactPackage>,
    trace_f32: Option<ShaderArtifactPackage>,
    temporal: Option<ShaderArtifactPackage>,
    history_copy: Option<ShaderArtifactPackage>,
    depth_copy: Option<ShaderArtifactPackage>,
    hiz: Option<ShaderArtifactPackage>,
}

impl SsrShaderPackages {
    fn from_world(world: &World) -> Self {
        Self {
            trace_f16: crate::shader_package::fixed(world, "ssr_f16"),
            trace_f32: crate::shader_package::fixed(world, "ssr_f32"),
            temporal: crate::shader_package::fixed(world, "ssr_temporal"),
            history_copy: crate::shader_package::fixed(world, "ssr_history_copy"),
            depth_copy: crate::shader_package::fixed(world, "ssao_history_copy"),
            hiz: crate::shader_package::fixed(world, "hiz_build"),
        }
    }

    fn trace(&self, supports_f16: bool) -> Option<&ShaderArtifactPackage> {
        if supports_f16 {
            self.trace_f16.as_ref()
        } else {
            self.trace_f32.as_ref()
        }
    }
}

/// Build-once GPU pipeline for the SSR compute pass.
///
/// The pipeline (with its shader module and bind group layout) is created on
/// the first frame and reused thereafter; per-frame work is limited to the
/// uniform buffer, sampler, and bind groups. The SSR kernel selects its
/// `f16`/`f32` variant from the device, so the bundle is keyed on that variant.
struct SsrPipelines {
    ssr_layout: BindGroupLayout,
    ssr_pipeline: ComputePipeline,
}

impl SsrPipelines {
    fn build(gpu: &GpuDevice, trace_package: &ShaderArtifactPackage) -> Result<Self, GpuError> {
        let ssr_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("ssr_bgl"),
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
                // binding 2: metallic_roughness texture
                BindGroupLayoutEntry {
                    binding: 2,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Uint,
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 3: hdr texture
                BindGroupLayoutEntry {
                    binding: 3,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: false },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 4: ssr_result (write-only storage)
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
                // binding 5: SsrParams uniform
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
                sampled_tex_entry(6),
                // binding 8: hiz_pyramid (SSR-owned, read-only)
                BindGroupLayoutEntry {
                    binding: 8,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        })?;

        let ssr_pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("ssr_layout"),
            bind_group_layouts: &[Some(&ssr_layout)],
            immediate_size: 0,
        })?;

        let ssr_module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("ssr_shader"),
            package: trace_package,
        })?;

        let ssr_pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("ssr_pipeline"),
            layout: Some(&ssr_pipeline_layout),
            module: &ssr_module,
            entry_point: Some("cs_main"),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })?;

        Ok(Self {
            ssr_layout,
            ssr_pipeline,
        })
    }
}

/// Number of HiZ mip levels for a viewport, capped to a sane maximum. Matches
/// `acacia-post::hiz::mip_level_count` (the `sample_hiz`/`hiz_build` layout).
fn ssr_hiz_mip_count(width: u32, height: u32) -> u32 {
    let max_dim = width.max(height);
    if max_dim == 0 {
        return 0;
    }
    let natural = (max_dim as f32).log2().floor() as u32 + 1;
    natural.min(SSR_HIZ_MAX_MIPS)
}

/// Dimensions of HiZ mip `level`: `max(base >> level, 1)`. Matches
/// `mip_dims`/`sample_hiz`.
fn ssr_hiz_mip_dims(width: u32, height: u32, level: u32) -> (u32, u32) {
    ((width >> level).max(1), (height >> level).max(1))
}

/// Element offset of mip `level` in the flat pyramid: summed element count of
/// preceding mips. Matches `mip_offset_elements`/`sample_hiz`.
fn ssr_hiz_mip_offset(width: u32, height: u32, level: u32) -> u32 {
    let mut offset = 0u32;
    for i in 0..level {
        let (w, h) = ssr_hiz_mip_dims(width, height, i);
        offset += w * h;
    }
    offset
}

/// Total flat-pyramid byte size for `levels` mips (4 bytes per f32 texel).
fn ssr_hiz_buffer_size(width: u32, height: u32, levels: u32) -> u64 {
    let mut total = 0u64;
    for level in 0..levels {
        let (w, h) = ssr_hiz_mip_dims(width, height, level);
        total += w as u64 * h as u64 * 4;
    }
    total
}

/// Cap on SSR HiZ mip levels. Matches the default `HiZConfig::max_mip_levels`.
const SSR_HIZ_MAX_MIPS: u32 = 10;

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

fn build_ssr_temporal_pipeline(
    gpu: &GpuDevice,
    shader_package: &ShaderArtifactPackage,
) -> Result<(BindGroupLayout, ComputePipeline), GpuError> {
    let bind_group_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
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
    })?;
    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("ssr_temporal_layout"),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    })?;
    let shader_module = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("ssr_temporal_shader"),
        package: shader_package,
    })?;
    let pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some("ssr_temporal_pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some("cs_main"),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })?;
    Ok((bind_group_layout, pipeline))
}

struct TextureCopyDispatch<'a> {
    src: &'a TextureView,
    dst: &'a TextureView,
    extent: [u32; 2],
    format: acacia_gpu::TextureFormat,
    shader_package: &'a ShaderArtifactPackage,
}

fn build_ssr_copy_pipeline(
    gpu: &GpuDevice,
    shader_package: &ShaderArtifactPackage,
    format: TextureFormat,
) -> Result<(BindGroupLayout, ComputePipeline), GpuError> {
    let bind_group_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("ssr_history_copy_bgl"),
        entries: &[
            sampled_tex_entry(0),
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::StorageTexture {
                    access: StorageTextureAccess::WriteOnly,
                    format,
                    view_dimension: TextureViewDimension::D2,
                },
                count: None,
            },
        ],
    })?;
    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("ssr_history_copy_layout"),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    })?;
    let shader_module = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("ssr_history_copy_shader"),
        package: shader_package,
    })?;
    let pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some("ssr_history_copy_pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some("cs_main"),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })?;
    Ok((bind_group_layout, pipeline))
}

/// Record a dispatch that copies a `src` view into a same-`(width, height)`
/// storage `dst` view of `format` onto the supplied compute pass, using the
/// `shader` (a verbatim channel copy whose storage binding matches `format`).
///
/// Used to populate the persistent SSR history textures (resolved SSR ->
/// `ssr_history` via `ssr_history_copy.wgsl`, current depth -> `prev_depth` via
/// `ssao_history_copy.wgsl`). The copy writes only the persistent destination,
/// so folding it into the existing `ssr` passes never perturbs `ssr_result` or
/// the lighting that samples it.
fn run_texture_copy(
    gpu: &GpuDevice,
    pass: &mut ComputePass<'_>,
    dispatch: TextureCopyDispatch<'_>,
) -> Result<(), GpuError> {
    let TextureCopyDispatch {
        src,
        dst,
        extent: [width, height],
        format,
        shader_package,
    } = dispatch;
    let (bind_group_layout, pipeline) = build_ssr_copy_pipeline(gpu, shader_package, format)?;

    let bind_group = gpu.create_bind_group(&BindGroupDescriptor {
        label: Some("ssr_history_copy_bg"),
        layout: &bind_group_layout,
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

    pass.set_pipeline(&pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    Ok(())
}

/// Create the shared bind group layout and the two compute pipelines (mip-0
/// seed from the depth texture, and 2x2 min downsample) for the SSR-owned HiZ
/// pyramid build. Reuses `shaders/post/hiz_build.wgsl` -- the same shader the
/// occlusion-culling `HiZBuildFeature` uses -- so the layout matches the
/// traversal indexing in `ssr.wgsl`.
fn build_ssr_hiz_pipelines(
    gpu: &GpuDevice,
    shader_package: &ShaderArtifactPackage,
) -> Result<(BindGroupLayout, ComputePipeline, ComputePipeline), GpuError> {
    let layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("ssr_hiz_bgl"),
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
                    ty: BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 2,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })?;

    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("ssr_hiz_layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    })?;

    let shader_module = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("ssr_hiz_shader"),
        package: shader_package,
    })?;

    let mip0_pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some("ssr_hiz_mip0"),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some("cs_mip0"),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })?;

    let down_pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some("ssr_hiz_down"),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some("cs_down"),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })?;

    Ok((layout, mip0_pipeline, down_pipeline))
}
