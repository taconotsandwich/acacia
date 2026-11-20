use super::*;
use crate::retarget::PipelineTarget;
use acacia_gpu::pipeline_cache::RenderPipelineRequest;
use acacia_shader::{ShaderError, ShaderLibrary};

/// ECS resource holding unlit pipeline requests and their bind group layouts.
pub struct UnlitPipelineRes {
    gpu: GpuDevice,
    opaque_pipeline: RenderPipelineRequest,
    cutoff_pipeline: RenderPipelineRequest,
    blend_pipeline: RenderPipelineRequest,
    /// Double-sided (cull-disabled) variant of [`Self::opaque_pipeline`].
    opaque_pipeline_double_sided: RenderPipelineRequest,
    /// Double-sided variant of [`Self::cutoff_pipeline`].
    cutoff_pipeline_double_sided: RenderPipelineRequest,
    /// Double-sided variant of [`Self::blend_pipeline`].
    blend_pipeline_double_sided: RenderPipelineRequest,
    pub camera_bg_layout: BindGroupLayoutHandle,
    pub media_camera_bg_layout: BindGroupLayoutHandle,
    pub model_bg_layout: BindGroupLayoutHandle,
    pub material_bg_layout: BindGroupLayoutHandle,
    pub empty_bg: acacia_gpu::api::BindGroup,
    /// Opaque pipeline compiled with the `GPU_DRIVEN_INSTANCING` define and a
    /// two-binding group-2 layout (instances + visible_indices). Selected by
    /// the `OpaqueUnlitFeature` GPU-driven branch for the homogeneous instanced
    /// draw; the default pipelines above are unaffected.
    gpu_driven_pipeline: RenderPipelineRequest,
    /// Raw group-2 layout for the GPU-driven pipeline, kept so the draw loop can
    /// build the inline bind group (binding 0 = instance_data, binding 1 =
    /// visible_instances) from graph-resolved buffers at execute time.
    pub gpu_driven_instance_bgl: acacia_gpu::api::BindGroupLayout,
    /// GPU-driven pipeline compiled with both `GPU_DRIVEN_INSTANCING` and
    /// `BINDLESS` (spec task #15). Identical to `gpu_driven_pipeline` except it
    /// adds a group-3 `binding_array<texture_2d<f32>>` + sampler and samples each
    /// instance's albedo by its per-instance `material_id`. Selected by the
    /// `OpaqueUnlitFeature` bindless branch when a `BindlessTextures` registry +
    /// `BindlessDraw { enabled: true }` opt-in are present; the other pipelines
    /// are unaffected. `None` when the adapter lacks the bindless features, so
    /// the bindless path is simply never taken there.
    bindless_pipeline: Option<RenderPipelineRequest>,
    /// Group-3 layout the bindless pipeline was built with (capacity
    /// `DEFAULT_BINDLESS_CAPACITY`). Bind groups from a `BindlessTextures` of the
    /// same capacity are layout-compatible with it. `None` mirrors
    /// `bindless_pipeline`.
    pub bindless_textures_bgl: Option<acacia_gpu::api::BindGroupLayout>,
    /// The targets the pipelines above draw into.
    pub target: PipelineTarget,
    static_pipelines: [RenderPipelineRequest; 4],
}

impl Resource for UnlitPipelineRes {}

impl UnlitPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &mut BindGroupStore,
        camera_layouts: [BindGroupLayoutHandle; 2],
        model_bg_layout: BindGroupLayoutHandle,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let material_bg_layout = UnlitMaterial::bind_group_layout(gpu, bind_groups);
        Self::build(
            gpu,
            shaders,
            bind_groups,
            camera_layouts,
            model_bg_layout,
            material_bg_layout,
            target_settings,
        )
    }

    /// These pipelines rebuilt for the targets of `target_settings`. They
    /// keep their bind group layouts, so the bind groups made for them stay
    /// valid.
    pub fn retargeted(
        self,
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let camera_layouts = [self.camera_bg_layout, self.media_camera_bg_layout];
        let (model_bg_layout, material_bg_layout) = (self.model_bg_layout, self.material_bg_layout);
        // The stale pipelines go before their replacements are built.
        drop(self);
        Self::build(
            gpu,
            shaders,
            bind_groups,
            camera_layouts,
            model_bg_layout,
            material_bg_layout,
            target_settings,
        )
    }

    fn build(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        camera_layouts: [BindGroupLayoutHandle; 2],
        model_bg_layout: BindGroupLayoutHandle,
        material_bg_layout: BindGroupLayoutHandle,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let [camera_bg_layout, media_camera_bg_layout] = camera_layouts;
        let target = PipelineTarget::of(target_settings);
        let PipelineTarget {
            hdr_format,
            depth_format,
            sample_count,
        } = target;

        let shader_package = crate::shader_package::fixed(shaders, "unlit_forward")?;
        let shader_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("unlit_shader"),
            package: &shader_package,
        })?;

        let camera_layout = bind_groups.get_layout(camera_bg_layout).unwrap();
        let model_layout = bind_groups.get_layout(model_bg_layout).unwrap();
        let material_layout = bind_groups.get_layout(material_bg_layout).unwrap();

        let empty_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("empty"),
                entries: &[],
            })?;

        let empty_bg = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("empty"),
            layout: &empty_layout,
            entries: &[],
        })?;

        let pipeline_layout = crate::binding_layouts::GeometryLayouts {
            camera: camera_layout,
            scene: &empty_layout,
            model: model_layout,
            material: material_layout,
        }
        .create(gpu, "unlit_pipeline")?;

        let media_camera = bind_groups.get_layout(media_camera_bg_layout)?;
        let media_layout = crate::binding_layouts::GeometryLayouts {
            camera: media_camera,
            scene: &empty_layout,
            model: model_layout,
            material: material_layout,
        }
        .create(gpu, "transparent vertex media")?;

        let vertex_layout = SurfaceVertex::layout();

        let make_pipeline = |label: &str,
                             module: &acacia_gpu::api::ShaderModule,
                             blend: Option<acacia_gpu::api::BlendState>,
                             depth_write: bool,
                             cull_mode: Option<acacia_gpu::api::Face>|
         -> Result<RenderPipelineRequest, acacia_gpu::GpuError> {
            RenderPipelineRequest::new(&acacia_gpu::api::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(if blend.is_some() {
                    &media_layout
                } else {
                    &pipeline_layout
                }),
                vertex: acacia_gpu::api::VertexState {
                    module,
                    entry_point: Some(if blend.is_some() {
                        "vs_media"
                    } else {
                        "vs_main"
                    }),
                    buffers: std::slice::from_ref(&vertex_layout),
                    compilation_options: Default::default(),
                },
                fragment: Some(acacia_gpu::api::FragmentState {
                    module,
                    entry_point: Some("fs_main"),
                    targets: &[Some(acacia_gpu::api::ColorTargetState {
                        format: hdr_format,
                        blend,
                        write_mask: acacia_gpu::api::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: acacia_gpu::api::PrimitiveState {
                    topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
                    front_face: acacia_gpu::api::FrontFace::Ccw,
                    cull_mode,
                    ..Default::default()
                },
                depth_stencil: Some(acacia_gpu::api::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(acacia_gpu::api::CompareFunction::Less),
                    stencil: acacia_gpu::api::StencilState::default(),
                    bias: acacia_gpu::api::DepthBiasState::default(),
                }),
                multisample: acacia_gpu::api::MultisampleState {
                    count: sample_count,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };

        let cull_back = Some(acacia_gpu::api::Face::Back);
        let opaque_pipeline = make_pipeline("unlit_opaque", &shader_module, None, true, cull_back)?;
        let cutoff_pipeline = make_pipeline("unlit_cutoff", &shader_module, None, true, cull_back)?;
        let blend_pipeline = make_pipeline(
            "unlit_blend",
            &shader_module,
            Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
            false,
            cull_back,
        )?;
        let opaque_pipeline_double_sided = make_pipeline(
            "unlit_opaque_double_sided",
            &shader_module,
            None,
            true,
            None,
        )?;
        let cutoff_pipeline_double_sided = make_pipeline(
            "unlit_cutoff_double_sided",
            &shader_module,
            None,
            true,
            None,
        )?;
        let blend_pipeline_double_sided = make_pipeline(
            "unlit_blend_double_sided",
            &shader_module,
            Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
            false,
            None,
        )?;

        let storage_package = crate::shader_package::variant(
            shaders,
            "unlit_forward",
            BTreeSet::from(["STORAGE_INSTANCES".to_string()]),
        )?;
        let storage_module =
            gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("unlit_static_instances"),
                package: &storage_package,
            })?;
        let static_pipelines = [
            make_pipeline(
                "unlit_static_opaque",
                &storage_module,
                None,
                true,
                cull_back,
            )?,
            make_pipeline(
                "unlit_static_cutoff",
                &storage_module,
                None,
                true,
                cull_back,
            )?,
            make_pipeline(
                "unlit_static_opaque_double_sided",
                &storage_module,
                None,
                true,
                None,
            )?,
            make_pipeline(
                "unlit_static_cutoff_double_sided",
                &storage_module,
                None,
                true,
                None,
            )?,
        ];

        // GPU-driven draws read model matrices from instances and visible indices
        // in group 2 instead of a per-model uniform.
        let mut gpu_driven_defines = BTreeSet::new();
        gpu_driven_defines.insert("GPU_DRIVEN_INSTANCING".to_string());
        let gpu_driven_package =
            crate::shader_package::variant(shaders, "unlit_forward", gpu_driven_defines)?;
        let gpu_driven_shader_module =
            gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("unlit_shader_gpu_driven"),
                package: &gpu_driven_package,
            })?;

        let gpu_driven_instance_bgl =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("instance_buffer_gpu_driven"),
                entries: &crate::binding_layouts::instance_entries(true),
            })?;

        let gpu_driven_pipeline_layout = crate::binding_layouts::GeometryLayouts {
            camera: camera_layout,
            scene: &empty_layout,
            model: &gpu_driven_instance_bgl,
            material: material_layout,
        }
        .create(gpu, "unlit_pipeline_gpu_driven")?;

        let gpu_driven_pipeline =
            RenderPipelineRequest::new(&acacia_gpu::api::RenderPipelineDescriptor {
                label: Some("unlit_gpu_driven"),
                layout: Some(&gpu_driven_pipeline_layout),
                vertex: acacia_gpu::api::VertexState {
                    module: &gpu_driven_shader_module,
                    entry_point: Some("vs_main"),
                    buffers: std::slice::from_ref(&vertex_layout),
                    compilation_options: Default::default(),
                },
                fragment: Some(acacia_gpu::api::FragmentState {
                    module: &gpu_driven_shader_module,
                    entry_point: Some("fs_main"),
                    targets: &[Some(acacia_gpu::api::ColorTargetState {
                        format: hdr_format,
                        blend: None,
                        write_mask: acacia_gpu::api::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: acacia_gpu::api::PrimitiveState {
                    topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
                    front_face: acacia_gpu::api::FrontFace::Ccw,
                    cull_mode: Some(acacia_gpu::api::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(acacia_gpu::api::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(acacia_gpu::api::CompareFunction::Less),
                    stencil: acacia_gpu::api::StencilState::default(),
                    bias: acacia_gpu::api::DepthBiasState::default(),
                }),
                multisample: acacia_gpu::api::MultisampleState {
                    count: sample_count,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })?;

        // Bindless multi-material GPU-driven variant (#15). Compiled with
        // GPU_DRIVEN_INSTANCING + BINDLESS, adding a dedicated group-3
        // `binding_array<texture_2d<f32>>` + sampler that each instance indexes
        // by its `material_id`. Built only when the adapter advertises the
        // bindless features, so on adapters lacking them this is `None` and the
        // gated bindless draw branch is simply never taken (transparent
        // fallback). The request creates a pipeline only when selected.
        let bindless_features = acacia_gpu::api::GraphicsFeatures::TEXTURE_BINDING_ARRAY
            | acacia_gpu::api::GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX
            | acacia_gpu::api::GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY;
        let (bindless_pipeline, bindless_textures_bgl) =
            if gpu.features().contains(bindless_features) {
                let mut bindless_defines = BTreeSet::new();
                bindless_defines.insert("GPU_DRIVEN_INSTANCING".to_string());
                bindless_defines.insert("BINDLESS".to_string());
                let bindless_package =
                    crate::shader_package::variant(shaders, "unlit_forward", bindless_defines)?;
                let bindless_shader_module =
                    gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                        label: Some("unlit_shader_bindless"),
                        package: &bindless_package,
                    })?;

                // Retain this layout for both the pipeline and its material registry.
                let bindless_textures_bgl =
                    gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                        label: Some("bindless_textures"),
                        entries: &crate::binding_layouts::bindless_entries(
                            crate::bindless::DEFAULT_BINDLESS_CAPACITY,
                        ),
                    })?;

                // The material group selects the bindless layout for this variant.
                let bindless_pipeline_layout = crate::binding_layouts::GeometryLayouts {
                    camera: camera_layout,
                    scene: &empty_layout,
                    model: &gpu_driven_instance_bgl,
                    material: &bindless_textures_bgl,
                }
                .create(gpu, "unlit_pipeline_bindless")?;

                let pipeline =
                    RenderPipelineRequest::new(&acacia_gpu::api::RenderPipelineDescriptor {
                        label: Some("unlit_bindless"),
                        layout: Some(&bindless_pipeline_layout),
                        vertex: acacia_gpu::api::VertexState {
                            module: &bindless_shader_module,
                            entry_point: Some("vs_main"),
                            buffers: std::slice::from_ref(&vertex_layout),
                            compilation_options: Default::default(),
                        },
                        fragment: Some(acacia_gpu::api::FragmentState {
                            module: &bindless_shader_module,
                            entry_point: Some("fs_main"),
                            targets: &[Some(acacia_gpu::api::ColorTargetState {
                                format: hdr_format,
                                blend: None,
                                write_mask: acacia_gpu::api::ColorWrites::ALL,
                            })],
                            compilation_options: Default::default(),
                        }),
                        primitive: acacia_gpu::api::PrimitiveState {
                            topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
                            front_face: acacia_gpu::api::FrontFace::Ccw,
                            cull_mode: Some(acacia_gpu::api::Face::Back),
                            ..Default::default()
                        },
                        depth_stencil: Some(acacia_gpu::api::DepthStencilState {
                            format: depth_format,
                            depth_write_enabled: Some(true),
                            depth_compare: Some(acacia_gpu::api::CompareFunction::Less),
                            stencil: acacia_gpu::api::StencilState::default(),
                            bias: acacia_gpu::api::DepthBiasState::default(),
                        }),
                        multisample: acacia_gpu::api::MultisampleState {
                            count: sample_count,
                            ..Default::default()
                        },
                        multiview_mask: None,
                        cache: None,
                    })?;

                (Some(pipeline), Some(bindless_textures_bgl))
            } else {
                (None, None)
            };

        Ok(Self {
            gpu: gpu.clone(),
            static_pipelines,
            opaque_pipeline,
            cutoff_pipeline,
            blend_pipeline,
            opaque_pipeline_double_sided,
            cutoff_pipeline_double_sided,
            blend_pipeline_double_sided,
            camera_bg_layout,
            media_camera_bg_layout,
            model_bg_layout,
            material_bg_layout,
            empty_bg,
            gpu_driven_pipeline,
            gpu_driven_instance_bgl,
            bindless_pipeline,
            bindless_textures_bgl,
            target,
        })
    }

    pub(crate) fn static_pipeline_for(
        &self,
        alpha_mode: AlphaMode,
        double_sided: bool,
    ) -> Result<Option<acacia_gpu::api::RenderPipeline>, acacia_gpu::GpuError> {
        let alpha = match alpha_mode {
            AlphaMode::Opaque => 0,
            AlphaMode::Cutoff(_) => 1,
            AlphaMode::Blend => return Ok(None),
        };
        self.static_pipelines[usize::from(double_sided) * 2 + alpha]
            .resolve(&self.gpu)
            .map(Some)
    }

    /// Select the alpha mode and culling variant, creating it on first use.
    pub fn pipeline_for(
        &self,
        alpha_mode: AlphaMode,
        double_sided: bool,
    ) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
        let request = match (alpha_mode, double_sided) {
            (AlphaMode::Opaque, false) => &self.opaque_pipeline,
            (AlphaMode::Cutoff(_), false) => &self.cutoff_pipeline,
            (AlphaMode::Blend, false) => &self.blend_pipeline,
            (AlphaMode::Opaque, true) => &self.opaque_pipeline_double_sided,
            (AlphaMode::Cutoff(_), true) => &self.cutoff_pipeline_double_sided,
            (AlphaMode::Blend, true) => &self.blend_pipeline_double_sided,
        };
        request.resolve(&self.gpu)
    }

    pub fn gpu_driven_pipeline(
        &self,
    ) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
        self.gpu_driven_pipeline.resolve(&self.gpu)
    }

    pub fn bindless_pipeline(
        &self,
    ) -> Result<Option<acacia_gpu::api::RenderPipeline>, acacia_gpu::GpuError> {
        self.bindless_pipeline
            .as_ref()
            .map(|request| request.resolve(&self.gpu))
            .transpose()
    }

    pub fn supports_bindless(&self) -> bool {
        self.bindless_pipeline.is_some()
    }
}
