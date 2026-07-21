/// Build-once GPU pipelines for the SSR compute and SSR-composite render passes.
///
/// Both pipelines (with their shader modules and bind group layouts) are created
/// on the first frame and reused thereafter; per-frame work is limited to the
/// uniform buffer, sampler, and bind groups. The SSR kernel selects its
/// `f16`/`f32` variant from the device, so the bundle is keyed on that variant.
struct SsrPipelines {
    ssr_layout: wgpu::BindGroupLayout,
    ssr_pipeline: wgpu::ComputePipeline,
    composite_layout: wgpu::BindGroupLayout,
    composite_pipeline: wgpu::RenderPipeline,
}

impl SsrPipelines {
    fn build(device: &wgpu::Device, supports_f16: bool) -> Self {
        let ssr_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ssr_bgl"),
            entries: &[
                // binding 0: depth texture
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 1: normal texture
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 2: metallic_roughness texture
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 3: hdr texture
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 4: ssr_result (write-only storage)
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
                // binding 5: SsrParams uniform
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
                // binding 6: env_cubemap (env-map fallback)
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::Cube,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 7: env_sampler
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                // binding 8: hiz_pyramid (SSR-owned, read-only)
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let ssr_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ssr_layout"),
            bind_group_layouts: &[Some(&ssr_layout)],
            immediate_size: 0,
        });

        let ssr_source = crate::precision::with_precision_prelude(
            include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssr.wgsl")),
            supports_f16,
        );
        let ssr_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ssr_shader"),
            source: wgpu::ShaderSource::Wgsl(ssr_source.into()),
        });

        let ssr_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("ssr_pipeline"),
            layout: Some(&ssr_pipeline_layout),
            module: &ssr_module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ssr_composite_bgl"),
            entries: &[
                // binding 0: ssr_result texture
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 1: sampler
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let composite_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("ssr_composite_layout"),
                bind_group_layouts: &[Some(&composite_layout)],
                immediate_size: 0,
            });

        let composite_source =
            include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssr_composite.wgsl"));
        let composite_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ssr_composite_shader"),
            source: wgpu::ShaderSource::Wgsl(composite_source.into()),
        });

        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ssr_composite_pipeline"),
            layout: Some(&composite_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &composite_module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &composite_module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        Self {
            ssr_layout,
            ssr_pipeline,
            composite_layout,
            composite_pipeline,
        }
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
fn sampled_tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

struct TextureCopyDispatch<'a> {
    src: &'a wgpu::TextureView,
    dst: &'a wgpu::TextureView,
    extent: [u32; 2],
    format: wgpu::TextureFormat,
    shader_source: &'a str,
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
    device: &wgpu::Device,
    pass: &mut wgpu::ComputePass<'_>,
    dispatch: TextureCopyDispatch<'_>,
) {
    let TextureCopyDispatch {
        src,
        dst,
        extent: [width, height],
        format,
        shader_source,
    } = dispatch;
    let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("ssr_history_copy_bgl"),
        entries: &[
            sampled_tex_entry(0),
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            },
        ],
    });

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ssr_history_copy_bg"),
        layout: &bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(src),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(dst),
            },
        ],
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("ssr_history_copy_layout"),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    });

    let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("ssr_history_copy_shader"),
        source: wgpu::ShaderSource::Wgsl(shader_source.into()),
    });

    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("ssr_history_copy_pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some("cs_main"),
        compilation_options: Default::default(),
        cache: None,
    });

    pass.set_pipeline(&pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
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
fn create_default_env_cubemap(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::Texture {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ssr_default_env_cubemap"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 6,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    // Neutral grey on every face: bright enough that fallback reflections are
    // visible without dominating the lighting, dim enough that they read as
    // an absence of a real reflection rather than a coloured stage prop.
    let grey: [u8; 4] = [128, 128, 128, 255];
    for face in 0..6 {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: face,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &grey,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    }
    texture
}

/// Create the shared bind group layout and the two compute pipelines (mip-0
/// seed from the depth texture, and 2x2 min downsample) for the SSR-owned HiZ
/// pyramid build. Reuses `shaders/post/hiz_build.wgsl` -- the same shader the
/// occlusion-culling `HiZBuildFeature` uses -- so the layout matches the
/// traversal indexing in `ssr.wgsl`.
fn build_ssr_hiz_pipelines(
    device: &wgpu::Device,
) -> (
    wgpu::BindGroupLayout,
    wgpu::ComputePipeline,
    wgpu::ComputePipeline,
) {
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("ssr_hiz_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("ssr_hiz_layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });

    let shader_source = include_str!(concat!(env!("OUT_DIR"), "/shaders/post/hiz_build.wgsl"));
    let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("ssr_hiz_shader"),
        source: wgpu::ShaderSource::Wgsl(shader_source.into()),
    });

    let mip0_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("ssr_hiz_mip0"),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some("cs_mip0"),
        compilation_options: Default::default(),
        cache: None,
    });

    let down_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("ssr_hiz_down"),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some("cs_down"),
        compilation_options: Default::default(),
        cache: None,
    });

    (layout, mip0_pipeline, down_pipeline)
}
