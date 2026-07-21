use super::*;

/// ECS resource holding the unlit render pipeline variants and their bind group layouts.
pub struct UnlitPipelineRes {
    pub opaque_pipeline: wgpu::RenderPipeline,
    pub cutoff_pipeline: wgpu::RenderPipeline,
    pub blend_pipeline: wgpu::RenderPipeline,
    /// Double-sided (cull-disabled) variant of [`Self::opaque_pipeline`].
    pub opaque_pipeline_double_sided: wgpu::RenderPipeline,
    /// Double-sided variant of [`Self::cutoff_pipeline`].
    pub cutoff_pipeline_double_sided: wgpu::RenderPipeline,
    /// Double-sided variant of [`Self::blend_pipeline`].
    pub blend_pipeline_double_sided: wgpu::RenderPipeline,
    pub camera_bg_layout: BindGroupLayoutHandle,
    pub model_bg_layout: BindGroupLayoutHandle,
    pub material_bg_layout: BindGroupLayoutHandle,
    pub instance_bg_layout: BindGroupLayoutHandle,
    pub empty_bg: wgpu::BindGroup,
    /// Opaque pipeline compiled with the `GPU_DRIVEN_INSTANCING` define and a
    /// two-binding group-4 layout (instances + visible_indices). Selected by
    /// the `OpaqueUnlitFeature` GPU-driven branch for the homogeneous instanced
    /// draw; the default pipelines above are unaffected.
    pub gpu_driven_pipeline: wgpu::RenderPipeline,
    /// Raw group-4 layout for the GPU-driven pipeline, kept so the draw loop can
    /// build the inline bind group (binding 0 = instance_data, binding 1 =
    /// visible_instances) from graph-resolved buffers at execute time.
    pub gpu_driven_instance_bgl: wgpu::BindGroupLayout,
    /// GPU-driven pipeline compiled with both `GPU_DRIVEN_INSTANCING` and
    /// `BINDLESS` (spec task #15). Identical to `gpu_driven_pipeline` except it
    /// adds a group-5 `binding_array<texture_2d<f32>>` + sampler and samples each
    /// instance's albedo by its per-instance `material_id`. Selected by the
    /// `OpaqueUnlitFeature` bindless branch when a `BindlessTextures` registry +
    /// `BindlessDraw { enabled: true }` opt-in are present; the other pipelines
    /// are unaffected. `None` when the adapter lacks the bindless features, so
    /// the bindless path is simply never taken there.
    pub bindless_pipeline: Option<wgpu::RenderPipeline>,
    /// Group-5 layout the bindless pipeline was built with (capacity
    /// `DEFAULT_BINDLESS_CAPACITY`). Bind groups from a `BindlessTextures` of the
    /// same capacity are layout-compatible with it. `None` mirrors
    /// `bindless_pipeline`.
    pub bindless_textures_bgl: Option<wgpu::BindGroupLayout>,
}

impl Resource for UnlitPipelineRes {}

impl UnlitPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        bind_groups: &mut BindGroupStore,
        camera_bg_layout: BindGroupLayoutHandle,
        model_bg_layout: BindGroupLayoutHandle,
        instance_bg_layout: BindGroupLayoutHandle,
        target_settings: &RenderTargetSettings,
    ) -> Self {
        let hdr_format = target_settings.hdr_format;
        let depth_format = target_settings.depth_format;
        let sample_count = target_settings.sample_count;
        let material_bg_layout = UnlitMaterial::bind_group_layout(gpu, bind_groups);

        let shader_source = UnlitMaterial::shader_source();
        let shader_module = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("unlit_shader"),
                source: wgpu::ShaderSource::Wgsl(shader_source.into()),
            });

        let camera_layout = bind_groups.get_layout(camera_bg_layout).unwrap();
        let model_layout = bind_groups.get_layout(model_bg_layout).unwrap();
        let material_layout = bind_groups.get_layout(material_bg_layout).unwrap();
        let instance_layout = bind_groups.get_layout(instance_bg_layout).unwrap();

        let empty_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("empty"),
                    entries: &[],
                });

        let empty_bg = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("empty"),
            layout: &empty_layout,
            entries: &[],
        });

        let pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("unlit_pipeline"),
                    bind_group_layouts: &[
                        Some(camera_layout),
                        Some(&empty_layout),
                        Some(model_layout),
                        Some(material_layout),
                        Some(instance_layout),
                    ],
                    immediate_size: 0,
                });

        let vertex_layout = SurfaceVertex::layout();

        let make_pipeline = |label: &str,
                             blend: Option<wgpu::BlendState>,
                             depth_write: bool,
                             cull_mode: Option<wgpu::Face>|
         -> wgpu::RenderPipeline {
            gpu.device()
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader_module,
                        entry_point: Some("vs_main"),
                        buffers: std::slice::from_ref(&vertex_layout),
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader_module,
                        entry_point: Some("fs_main"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: hdr_format,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: depth_format,
                        depth_write_enabled: Some(depth_write),
                        depth_compare: Some(wgpu::CompareFunction::Less),
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    }),
                    multisample: wgpu::MultisampleState {
                        count: sample_count,
                        ..Default::default()
                    },
                    multiview_mask: None,
                    cache: None,
                })
        };

        let cull_back = Some(wgpu::Face::Back);
        let opaque_pipeline = make_pipeline("unlit_opaque", None, true, cull_back);
        let cutoff_pipeline = make_pipeline("unlit_cutoff", None, true, cull_back);
        let blend_pipeline = make_pipeline(
            "unlit_blend",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
            cull_back,
        );
        let opaque_pipeline_double_sided =
            make_pipeline("unlit_opaque_double_sided", None, true, None);
        let cutoff_pipeline_double_sided =
            make_pipeline("unlit_cutoff_double_sided", None, true, None);
        let blend_pipeline_double_sided = make_pipeline(
            "unlit_blend_double_sided",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
            None,
        );

        // GPU-driven instanced variant. Compiled from the same shader with the
        // GPU_DRIVEN_INSTANCING define, using a two-binding group-4 layout
        // (instances + visible_indices). The group-2 model uniform layout is
        // still listed so groups 0/1/3 keep their indices; the draw loop simply
        // never binds group 2 on this path. This costs one extra pipeline at
        // init and changes no behavior unless the GPU-driven branch selects it.
        let mut gpu_driven_defines = BTreeSet::new();
        gpu_driven_defines.insert("GPU_DRIVEN_INSTANCING".to_string());
        let gpu_driven_shader_source =
            UnlitMaterial::shader_source_with_defines(&gpu_driven_defines);
        let gpu_driven_shader_module =
            gpu.device()
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("unlit_shader_gpu_driven"),
                    source: wgpu::ShaderSource::Wgsl(gpu_driven_shader_source.into()),
                });

        let gpu_driven_instance_bgl =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("instance_buffer_gpu_driven"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::VERTEX,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Storage { read_only: true },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::VERTEX,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Storage { read_only: true },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                });

        // The GPU_DRIVEN_INSTANCING shader omits the group-2 model uniform, so
        // group 2 here is the empty layout (not model_layout). Groups 0/1/3/4
        // keep their indices so camera/material/instance bindings line up.
        let gpu_driven_pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("unlit_pipeline_gpu_driven"),
                    bind_group_layouts: &[
                        Some(camera_layout),
                        Some(&empty_layout),
                        Some(&empty_layout),
                        Some(material_layout),
                        Some(&gpu_driven_instance_bgl),
                    ],
                    immediate_size: 0,
                });

        let gpu_driven_pipeline =
            gpu.device()
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("unlit_gpu_driven"),
                    layout: Some(&gpu_driven_pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &gpu_driven_shader_module,
                        entry_point: Some("vs_main"),
                        buffers: std::slice::from_ref(&vertex_layout),
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &gpu_driven_shader_module,
                        entry_point: Some("fs_main"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: hdr_format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: Some(wgpu::Face::Back),
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: depth_format,
                        depth_write_enabled: Some(true),
                        depth_compare: Some(wgpu::CompareFunction::Less),
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    }),
                    multisample: wgpu::MultisampleState {
                        count: sample_count,
                        ..Default::default()
                    },
                    multiview_mask: None,
                    cache: None,
                });

        // Bindless multi-material GPU-driven variant (#15). Compiled with
        // GPU_DRIVEN_INSTANCING + BINDLESS, adding a dedicated group-5
        // `binding_array<texture_2d<f32>>` + sampler that each instance indexes
        // by its `material_id`. Built only when the adapter advertises the
        // bindless features, so on adapters lacking them this is `None` and the
        // gated bindless draw branch is simply never taken (transparent
        // fallback). Costs one extra pipeline at init and changes no behavior
        // unless the bindless opt-in selects it.
        let bindless_features = wgpu::Features::TEXTURE_BINDING_ARRAY
            | wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING
            | wgpu::Features::PARTIALLY_BOUND_BINDING_ARRAY;
        let (bindless_pipeline, bindless_textures_bgl) = if gpu
            .features()
            .contains(bindless_features)
        {
            let mut bindless_defines = BTreeSet::new();
            bindless_defines.insert("GPU_DRIVEN_INSTANCING".to_string());
            bindless_defines.insert("BINDLESS".to_string());
            let bindless_shader_source =
                UnlitMaterial::shader_source_with_defines(&bindless_defines);
            let bindless_shader_module =
                gpu.device()
                    .create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("unlit_shader_bindless"),
                        source: wgpu::ShaderSource::Wgsl(bindless_shader_source.into()),
                    });

            // Group-5 layout: the bindless albedo array + its sampler. Built
            // with the SAME descriptor `BindlessTextures::with_capacity`
            // uses (capacity DEFAULT_BINDLESS_CAPACITY), so a registry of
            // that capacity produces a layout-compatible bind group.
            let bindless_textures_bgl =
                gpu.device()
                    .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("bindless_textures"),
                        entries: &[
                            wgpu::BindGroupLayoutEntry {
                                binding: 0,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Texture {
                                    sample_type: wgpu::TextureSampleType::Float {
                                        filterable: true,
                                    },
                                    view_dimension: wgpu::TextureViewDimension::D2,
                                    multisampled: false,
                                },
                                count: Some(
                                    std::num::NonZeroU32::new(
                                        crate::bindless::DEFAULT_BINDLESS_CAPACITY,
                                    )
                                    .expect("capacity >= 1"),
                                ),
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 1,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                                count: None,
                            },
                            // Per-material params storage buffer (binding 2),
                            // matching `BindlessTextures`'s group-5 layout. The
                            // bindless fragment reads each instance's own
                            // base_color/tiling/offset/alpha_cutoff/has_texture
                            // here, replacing the shared group-3 uniform.
                            wgpu::BindGroupLayoutEntry {
                                binding: 2,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                                    has_dynamic_offset: false,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                        ],
                    });

            // Groups 0-4 are exactly the gpu_driven layout; group 5 is the
            // bindless array. The non-bindless pipelines' layouts are
            // untouched.
            let bindless_pipeline_layout =
                gpu.device()
                    .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("unlit_pipeline_bindless"),
                        bind_group_layouts: &[
                            Some(camera_layout),
                            Some(&empty_layout),
                            Some(&empty_layout),
                            Some(material_layout),
                            Some(&gpu_driven_instance_bgl),
                            Some(&bindless_textures_bgl),
                        ],
                        immediate_size: 0,
                    });

            let pipeline = gpu
                .device()
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("unlit_bindless"),
                    layout: Some(&bindless_pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &bindless_shader_module,
                        entry_point: Some("vs_main"),
                        buffers: std::slice::from_ref(&vertex_layout),
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &bindless_shader_module,
                        entry_point: Some("fs_main"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: hdr_format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: Some(wgpu::Face::Back),
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: depth_format,
                        depth_write_enabled: Some(true),
                        depth_compare: Some(wgpu::CompareFunction::Less),
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    }),
                    multisample: wgpu::MultisampleState {
                        count: sample_count,
                        ..Default::default()
                    },
                    multiview_mask: None,
                    cache: None,
                });

            (Some(pipeline), Some(bindless_textures_bgl))
        } else {
            (None, None)
        };

        Self {
            opaque_pipeline,
            cutoff_pipeline,
            blend_pipeline,
            opaque_pipeline_double_sided,
            cutoff_pipeline_double_sided,
            blend_pipeline_double_sided,
            camera_bg_layout,
            model_bg_layout,
            material_bg_layout,
            instance_bg_layout,
            empty_bg,
            gpu_driven_pipeline,
            gpu_driven_instance_bgl,
            bindless_pipeline,
            bindless_textures_bgl,
        }
    }

    /// Select the pipeline matching the given alpha mode. `double_sided`
    /// selects the cull-disabled variant so back faces are rasterized.
    pub fn pipeline_for(&self, alpha_mode: AlphaMode, double_sided: bool) -> &wgpu::RenderPipeline {
        match (alpha_mode, double_sided) {
            (AlphaMode::Opaque, false) => &self.opaque_pipeline,
            (AlphaMode::Cutoff(_), false) => &self.cutoff_pipeline,
            (AlphaMode::Blend, false) => &self.blend_pipeline,
            (AlphaMode::Opaque, true) => &self.opaque_pipeline_double_sided,
            (AlphaMode::Cutoff(_), true) => &self.cutoff_pipeline_double_sided,
            (AlphaMode::Blend, true) => &self.blend_pipeline_double_sided,
        }
    }
}
