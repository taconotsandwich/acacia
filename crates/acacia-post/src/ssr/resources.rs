struct SsrShaderPackages {
    trace_f16: Option<ShaderArtifactPackage>,
    trace_f32: Option<ShaderArtifactPackage>,
    composite: Option<ShaderArtifactPackage>,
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
            composite: crate::shader_package::fixed(world, "ssr_composite"),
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

/// Build-once GPU pipelines for the SSR compute and SSR-composite render passes.
///
/// Both pipelines (with their shader modules and bind group layouts) are created
/// on the first frame and reused thereafter; per-frame work is limited to the
/// uniform buffer, sampler, and bind groups. The SSR kernel selects its
/// `f16`/`f32` variant from the device, so the bundle is keyed on that variant.
struct SsrPipelines {
    ssr_layout: BindGroupLayout,
    ssr_pipeline: ComputePipeline,
    composite_layout: BindGroupLayout,
    composite_pipeline: RenderPipeline,
}

impl SsrPipelines {
    fn build(
        gpu: &GpuDevice,
        trace_package: &ShaderArtifactPackage,
        composite_package: &ShaderArtifactPackage,
    ) -> Result<Self, GpuError> {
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
                        sample_type: TextureSampleType::Float { filterable: false },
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
                        sample_type: TextureSampleType::Float { filterable: false },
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
                // binding 6: env_cubemap (env-map fallback)
                BindGroupLayoutEntry {
                    binding: 6,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::Cube,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 7: env_sampler
                BindGroupLayoutEntry {
                    binding: 7,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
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

        let composite_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("ssr_composite_bgl"),
            entries: &[
                // binding 0: ssr_result texture
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 1: sampler
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        })?;

        let composite_pipeline_layout =
            gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("ssr_composite_layout"),
                bind_group_layouts: &[Some(&composite_layout)],
                immediate_size: 0,
            })?;

        let composite_module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("ssr_composite_shader"),
            package: composite_package,
        })?;
        let targets = [Some(ColorTargetState {
            format: TextureFormat::Rgba16Float,
            blend: Some(BlendState::ALPHA_BLENDING),
            write_mask: ColorWrites::ALL,
        })];

        let composite_pipeline = gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("ssr_composite_pipeline"),
            layout: Some(&composite_pipeline_layout),
            vertex: VertexState {
                module: &composite_module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &composite_module,
                entry_point: Some("fs_main"),
                targets: &targets,
                compilation_options: PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        })?;

        Ok(Self {
            ssr_layout,
            ssr_pipeline,
            composite_layout,
            composite_pipeline,
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SsrParamsGpu {
    proj: [f32; 16],
    inv_proj: [f32; 16],
    inv_view: [f32; 16],
    // GBuffer normals are written in world space (see shaders/pbr/gbuffer.wgsl);
    // the SSR shader needs the view matrix to transform them into the
    // view-space frame used by the screen-space ray march.
    view: [f32; 16],
    viewport_size: [f32; 2],
    max_steps: u32,
    thickness: f32,
    max_distance: f32,
    env_intensity: f32,
    // `prefilter_mip_count - 1`, used to scale roughness into the
    // prefiltered cube's mip range on miss. 0.0 collapses the shader to
    // mip 0 -- exactly the pre-IBL behavior -- which is what happens
    // when only a raw skybox cube is bound.
    env_mip_max: f32,
    // Number of mip levels in the bound HiZ pyramid. 0 disables HiZ
    // traversal and selects the linear-march fallback in the shader.
    hiz_mip_count: u32,
}

/// GPU-side uniform matching `HiZParams` in `shaders/post/hiz_build.wgsl`.
/// Padded to 32 bytes for uniform-buffer alignment. Mirrors the layout in
/// `acacia-post::hiz`; duplicated here so SSR owns its pyramid build without
/// depending on that module's private items.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SsrHiZParamsGpu {
    src_offset: u32,
    dst_offset: u32,
    src_dims: [u32; 2],
    dst_dims: [u32; 2],
    _pad: [u32; 2],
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

/// GPU-side uniform layout matching `SsrTemporalParams` in `ssr_temporal.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SsrTemporalParamsGpu {
    view_proj: [f32; 16],
    inv_view_proj: [f32; 16],
    prev_view_proj: [f32; 16],
    inv_prev_view_proj: [f32; 16],
    viewport_size: [f32; 2],
    history_weight: f32,
    depth_reject: f32,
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

struct TextureCopyDispatch<'a> {
    src: &'a TextureView,
    dst: &'a TextureView,
    extent: [u32; 2],
    format: acacia_gpu::TextureFormat,
    shader_package: &'a ShaderArtifactPackage,
}

/// Record a dispatch that copies a `src` view into a same-`(width, height)`
/// storage `dst` view of `format` onto the supplied compute pass, using the
/// `shader` (a verbatim channel copy whose storage binding matches `format`).
///
/// Used to populate the persistent SSR history textures (resolved SSR ->
/// `ssr_history` via `ssr_history_copy.wgsl`, current depth -> `prev_depth` via
/// `ssao_history_copy.wgsl`). The copy writes only the persistent destination,
/// so folding it into the existing `ssr` passes never perturbs `ssr_result` or
/// the composite.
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

    pass.set_pipeline(&pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    Ok(())
}

fn active_camera_view_projection(world: &World) -> (Mat4, Mat4, Mat4, Mat4) {
    let mut selected: Option<(i32, Mat4, Mat4)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), ()>(|(camera, transform)| {
        if !camera.enabled {
            return;
        }
        if selected
            .as_ref()
            .is_some_and(|(priority, _, _)| *priority >= camera.priority)
        {
            return;
        }
        selected = Some((
            camera.priority,
            camera.projection_matrix(),
            camera.view_matrix(transform),
        ));
    });

    let (proj, view) = selected
        .map(|(_, p, v)| (p, v))
        .unwrap_or((Mat4::IDENTITY, Mat4::IDENTITY));
    (proj, proj.inverse(), view.inverse(), view)
}

/// Build a neutral-grey 1x1x6 cubemap. Used as the env-map fallback when no
/// `Skybox` resource is in the world (or its cubemap handle is the
/// placeholder), so the SSR shader can always sample group-0 binding 6 even
/// when the scene has no skybox configured. The texture is tiny (24 bytes of
/// pixel data) and is rebuilt each frame the fallback is needed; SSR is the
/// only consumer, so caching it would only matter under measurable
/// allocator pressure.
fn create_default_env_cubemap(
    gpu: &GpuDevice,
    ctx: &mut ComputePassContext<'_>,
) -> Result<Texture, GpuError> {
    let texture = gpu.create_texture(&TextureDescriptor {
        label: Some("ssr_default_env_cubemap"),
        size: Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 6,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: acacia_gpu::TextureFormat::Rgba8Unorm,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    })?;
    // Neutral grey on every face: bright enough that fallback reflections are
    // visible without dominating the lighting, dim enough that they read as
    // an absence of a real reflection rather than a coloured stage prop.
    let grey: [u8; 4] = [128, 128, 128, 255];
    for face in 0..6 {
        ctx.write_texture(
            TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: Origin3d {
                    x: 0,
                    y: 0,
                    z: face,
                },
                aspect: TextureAspect::All,
            },
            &grey,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    }
    Ok(texture)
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
