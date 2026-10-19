use super::*;
use crate::retarget::PipelineTarget;
use acacia_shader::{ShaderError, ShaderLibrary};

/// ECS resource holding the PBR gbuffer render pipeline and its bind group layouts.
///
/// Each pipeline is compiled across two orthogonal axes: an `LOD_CROSSFADE`
/// axis (baseline vs. crossfade shader variant) and a cull axis (back-face
/// culling for single-sided materials vs. no culling for double-sided ones).
/// The per-draw selection reads `DrawCommand::crossfade` and
/// `DrawCommand::double_sided`. All variants reuse the same pipeline layout
/// (bind group layouts are identical between variants).
pub struct PbrPipelineRes {
    pub opaque_pipeline: acacia_gpu::api::RenderPipeline,
    pub transparent_pipeline: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::opaque_pipeline`].
    pub opaque_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::transparent_pipeline`].
    pub transparent_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    /// Double-sided (cull-disabled) variant of [`Self::opaque_pipeline`].
    pub opaque_pipeline_double_sided: acacia_gpu::api::RenderPipeline,
    /// Double-sided variant of [`Self::opaque_pipeline_crossfade`].
    pub opaque_pipeline_crossfade_double_sided: acacia_gpu::api::RenderPipeline,
    /// Double-sided variant of [`Self::transparent_pipeline`].
    pub transparent_pipeline_double_sided: acacia_gpu::api::RenderPipeline,
    /// Double-sided variant of [`Self::transparent_pipeline_crossfade`].
    pub transparent_pipeline_crossfade_double_sided: acacia_gpu::api::RenderPipeline,
    /// Forward-opaque pipeline for extension-lobe PBR materials. Shares the
    /// forward (lit) pipeline layout and `fs_forward_main`, but writes only the
    /// `hdr` target with depth-test + depth-write on and no blending, so it
    /// composites opaque geometry over the deferred lighting result. Routed to
    /// only when a material declares extension lobe flags; plain
    /// metallic-roughness PBR still takes the byte-identical G-buffer path.
    pub forward_opaque_pipeline: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::forward_opaque_pipeline`].
    pub forward_opaque_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    /// Double-sided variant of [`Self::forward_opaque_pipeline`].
    pub forward_opaque_pipeline_double_sided: acacia_gpu::api::RenderPipeline,
    /// Double-sided variant of [`Self::forward_opaque_pipeline_crossfade`].
    pub forward_opaque_pipeline_crossfade_double_sided: acacia_gpu::api::RenderPipeline,
    /// Forward-transmissive pipeline for PBR materials with the transmission
    /// lobe (KHR_materials_transmission / _volume / _ior). Same opaque depth
    /// semantics as the forward-opaque family (depth-test + depth-write on,
    /// no blending: transmission is glass, not alpha blending) but renders
    /// with `fs_transmissive` after the scene-color snapshot, with the
    /// snapshot sharing bind group 1 with the lights.
    pub forward_transmissive_pipeline: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::forward_transmissive_pipeline`].
    pub forward_transmissive_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    /// Double-sided variant of [`Self::forward_transmissive_pipeline`].
    pub forward_transmissive_pipeline_double_sided: acacia_gpu::api::RenderPipeline,
    /// Double-sided variant of [`Self::forward_transmissive_pipeline_crossfade`].
    pub forward_transmissive_pipeline_crossfade_double_sided: acacia_gpu::api::RenderPipeline,
    pub camera_bg_layout: BindGroupLayoutHandle,
    pub light_bg_layout: BindGroupLayoutHandle,
    pub model_bg_layout: BindGroupLayoutHandle,
    pub material_bg_layout: BindGroupLayoutHandle,
    /// Layout of the scene-color snapshot and lights (group 1 of the
    /// transmissive pipeline): the mip-pyramided opaque scene texture, its
    /// sampler, and the `SceneColorParams` uniform. Stored raw (not in the
    /// `BindGroupStore`) like the deferred-lighting layouts; the
    /// `SceneColorTarget` resource creates its per-frame bind group from it.
    pub scene_color_bg_layout: acacia_gpu::api::BindGroupLayout,
    pub empty_bg: acacia_gpu::api::BindGroup,
    /// The targets the pipelines above draw into.
    pub target: PipelineTarget,
}

impl Resource for PbrPipelineRes {}

impl PbrPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &mut BindGroupStore,
        layouts: ForwardPipelineLayouts,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let material_bg_layout = PbrMaterial::bind_group_layout(gpu, bind_groups);
        Self::build(
            gpu,
            shaders,
            bind_groups,
            layouts,
            material_bg_layout,
            target_settings,
        )
    }

    /// These pipelines rebuilt for the targets of `target_settings`. They
    /// keep their bind group layouts, so the bind groups made for them stay
    /// valid.
    pub fn retargeted(
        &self,
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let layouts = ForwardPipelineLayouts {
            camera_bg_layout: self.camera_bg_layout,
            light_bg_layout: self.light_bg_layout,
            model_bg_layout: self.model_bg_layout,
        };
        Self::build(
            gpu,
            shaders,
            bind_groups,
            layouts,
            self.material_bg_layout,
            target_settings,
        )
    }

    fn build(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        layouts: ForwardPipelineLayouts,
        material_bg_layout: BindGroupLayoutHandle,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let target = PipelineTarget::of(target_settings);
        let PipelineTarget {
            hdr_format,
            depth_format,
            sample_count,
        } = target;

        let shader_package = crate::shader_package::fixed(shaders, "pbr_gbuffer")?;
        let shader_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("pbr_gbuffer_shader"),
            package: &shader_package,
        })?;

        let mut crossfade_defines = BTreeSet::new();
        crossfade_defines.insert("LOD_CROSSFADE".to_string());
        let crossfade_package =
            crate::shader_package::variant(shaders, "pbr_gbuffer", crossfade_defines)?;
        let crossfade_shader_module =
            gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("pbr_gbuffer_shader_crossfade"),
                package: &crossfade_package,
            })?;

        let camera_layout = bind_groups.get_layout(layouts.camera_bg_layout).unwrap();
        let light_layout = bind_groups.get_layout(layouts.light_bg_layout).unwrap();
        let model_layout = bind_groups.get_layout(layouts.model_bg_layout).unwrap();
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
        .create(gpu, "pbr_gbuffer_pipeline")?;
        let transparent_pipeline_layout = crate::binding_layouts::GeometryLayouts {
            camera: camera_layout,
            scene: light_layout,
            model: model_layout,
            material: material_layout,
        }
        .create(gpu, "pbr_transparent_pipeline")?;

        // Scene-color snapshot bind group layout (group 1 of the transmissive
        // pipeline): lights plus the mip-pyramided opaque scene texture + trilinear
        // sampler + SceneColorParams uniform, all fragment-stage. This is the
        // transmissive fragment stage's only addition over the forward
        // budget: 16 sampled textures + 13 samplers total (material group is
        // 15 + 12), landing at exactly the device's 16-sampled-textures limit.
        let scene_color_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("pbr_scene_color_bgl"),
                entries: &[
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            })?;
        let transmissive_pipeline_layout = crate::binding_layouts::GeometryLayouts {
            camera: camera_layout,
            scene: &scene_color_bg_layout,
            model: model_layout,
            material: material_layout,
        }
        .create(gpu, "pbr_forward_transmissive_pipeline")?;

        let vertex_layout = SurfaceVertex::layout();

        let make_opaque = |label: &'static str,
                           module: &acacia_gpu::api::ShaderModule,
                           cull_mode: Option<acacia_gpu::api::Face>| {
            gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: acacia_gpu::api::VertexState {
                    module,
                    entry_point: Some("vs_main"),
                    buffers: std::slice::from_ref(&vertex_layout),
                    compilation_options: Default::default(),
                },
                fragment: Some(acacia_gpu::api::FragmentState {
                    module,
                    entry_point: Some("fs_main"),
                    targets: &[
                        Some(acacia_gpu::api::ColorTargetState {
                            format: acacia_gpu::api::TextureFormat::Rgba8Unorm,
                            blend: None,
                            write_mask: acacia_gpu::api::ColorWrites::ALL,
                        }),
                        Some(acacia_gpu::api::ColorTargetState {
                            format: acacia_gpu::api::TextureFormat::Rgba16Float,
                            blend: None,
                            write_mask: acacia_gpu::api::ColorWrites::ALL,
                        }),
                        Some(acacia_gpu::api::ColorTargetState {
                            format: acacia_gpu::api::TextureFormat::Rg8Unorm,
                            blend: None,
                            write_mask: acacia_gpu::api::ColorWrites::ALL,
                        }),
                        // emissive (alpha packs NDC depth for world pos reconstruction)
                        Some(acacia_gpu::api::ColorTargetState {
                            format: acacia_gpu::api::TextureFormat::Rgba16Float,
                            blend: None,
                            write_mask: acacia_gpu::api::ColorWrites::ALL,
                        }),
                    ],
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
            })
        };

        let make_transparent =
            |label: &'static str,
             module: &acacia_gpu::api::ShaderModule,
             cull_mode: Option<acacia_gpu::api::Face>| {
                gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&transparent_pipeline_layout),
                    vertex: acacia_gpu::api::VertexState {
                        module,
                        entry_point: Some("vs_main"),
                        buffers: std::slice::from_ref(&vertex_layout),
                        compilation_options: Default::default(),
                    },
                    fragment: Some(acacia_gpu::api::FragmentState {
                        module,
                        entry_point: Some("fs_forward_main"),
                        targets: &[Some(acacia_gpu::api::ColorTargetState {
                            format: hdr_format,
                            blend: Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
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
                        depth_write_enabled: Some(false),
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

        // Forward-opaque: same forward (lit) layout and `fs_forward_main` as the
        // transparent family, but opaque compositing over the deferred `hdr`
        // result: no blending, depth-test + depth-write on. The color target
        // masks alpha (`ColorWrites::COLOR`) so the deferred pass's `hdr.a` (1.0)
        // survives and the composite stays byte-consistent with pure deferred.
        // Pipeline objects still multiply only along the existing cull x
        // crossfade axes; extension lobes are uniform-flag-driven, not new
        // pipeline permutations.
        let make_forward_opaque =
            |label: &'static str,
             module: &acacia_gpu::api::ShaderModule,
             cull_mode: Option<acacia_gpu::api::Face>| {
                gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&transparent_pipeline_layout),
                    vertex: acacia_gpu::api::VertexState {
                        module,
                        entry_point: Some("vs_main"),
                        buffers: std::slice::from_ref(&vertex_layout),
                        compilation_options: Default::default(),
                    },
                    fragment: Some(acacia_gpu::api::FragmentState {
                        module,
                        entry_point: Some("fs_forward_main"),
                        targets: &[Some(acacia_gpu::api::ColorTargetState {
                            format: hdr_format,
                            blend: None,
                            write_mask: acacia_gpu::api::ColorWrites::COLOR,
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
                })
            };

        // Forward-transmissive: the forward-opaque configuration (no blending,
        // depth-test + depth-write on, alpha masked out of the color writes)
        // with the `fs_transmissive` entry point and the 6-group layout that
        // binds lights and the scene-color snapshot at group 1. Depth-write stays ON:
        // transmissive surfaces are opaque geometry for depth purposes (glass,
        // not alpha blending), so they must occlude later passes (transparents,
        // depth-reading post effects) exactly like forward-opaque draws.
        let make_forward_transmissive =
            |label: &'static str,
             module: &acacia_gpu::api::ShaderModule,
             cull_mode: Option<acacia_gpu::api::Face>| {
                gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&transmissive_pipeline_layout),
                    vertex: acacia_gpu::api::VertexState {
                        module,
                        entry_point: Some("vs_main"),
                        buffers: std::slice::from_ref(&vertex_layout),
                        compilation_options: Default::default(),
                    },
                    fragment: Some(acacia_gpu::api::FragmentState {
                        module,
                        entry_point: Some("fs_transmissive"),
                        targets: &[Some(acacia_gpu::api::ColorTargetState {
                            format: hdr_format,
                            blend: None,
                            write_mask: acacia_gpu::api::ColorWrites::COLOR,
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
                })
            };

        let cull_back = Some(acacia_gpu::api::Face::Back);
        let opaque_pipeline = make_opaque("pbr_gbuffer_opaque", &shader_module, cull_back)?;
        let opaque_pipeline_crossfade = make_opaque(
            "pbr_gbuffer_opaque_crossfade",
            &crossfade_shader_module,
            cull_back,
        )?;
        let opaque_pipeline_double_sided =
            make_opaque("pbr_gbuffer_opaque_double_sided", &shader_module, None)?;
        let opaque_pipeline_crossfade_double_sided = make_opaque(
            "pbr_gbuffer_opaque_crossfade_double_sided",
            &crossfade_shader_module,
            None,
        )?;
        let transparent_pipeline =
            make_transparent("pbr_forward_transparent", &shader_module, cull_back)?;
        let transparent_pipeline_crossfade = make_transparent(
            "pbr_forward_transparent_crossfade",
            &crossfade_shader_module,
            cull_back,
        )?;
        let transparent_pipeline_double_sided =
            make_transparent("pbr_forward_transparent_double_sided", &shader_module, None)?;
        let transparent_pipeline_crossfade_double_sided = make_transparent(
            "pbr_forward_transparent_crossfade_double_sided",
            &crossfade_shader_module,
            None,
        )?;
        let forward_opaque_pipeline =
            make_forward_opaque("pbr_forward_opaque", &shader_module, cull_back)?;
        let forward_opaque_pipeline_crossfade = make_forward_opaque(
            "pbr_forward_opaque_crossfade",
            &crossfade_shader_module,
            cull_back,
        )?;
        let forward_opaque_pipeline_double_sided =
            make_forward_opaque("pbr_forward_opaque_double_sided", &shader_module, None)?;
        let forward_opaque_pipeline_crossfade_double_sided = make_forward_opaque(
            "pbr_forward_opaque_crossfade_double_sided",
            &crossfade_shader_module,
            None,
        )?;
        let forward_transmissive_pipeline =
            make_forward_transmissive("pbr_forward_transmissive", &shader_module, cull_back)?;
        let forward_transmissive_pipeline_crossfade = make_forward_transmissive(
            "pbr_forward_transmissive_crossfade",
            &crossfade_shader_module,
            cull_back,
        )?;
        let forward_transmissive_pipeline_double_sided = make_forward_transmissive(
            "pbr_forward_transmissive_double_sided",
            &shader_module,
            None,
        )?;
        let forward_transmissive_pipeline_crossfade_double_sided = make_forward_transmissive(
            "pbr_forward_transmissive_crossfade_double_sided",
            &crossfade_shader_module,
            None,
        )?;

        Ok(Self {
            opaque_pipeline,
            transparent_pipeline,
            opaque_pipeline_crossfade,
            transparent_pipeline_crossfade,
            opaque_pipeline_double_sided,
            opaque_pipeline_crossfade_double_sided,
            transparent_pipeline_double_sided,
            transparent_pipeline_crossfade_double_sided,
            forward_opaque_pipeline,
            forward_opaque_pipeline_crossfade,
            forward_opaque_pipeline_double_sided,
            forward_opaque_pipeline_crossfade_double_sided,
            forward_transmissive_pipeline,
            forward_transmissive_pipeline_crossfade,
            forward_transmissive_pipeline_double_sided,
            forward_transmissive_pipeline_crossfade_double_sided,
            camera_bg_layout: layouts.camera_bg_layout,
            light_bg_layout: layouts.light_bg_layout,
            model_bg_layout: layouts.model_bg_layout,
            material_bg_layout,
            scene_color_bg_layout,
            empty_bg,
            target,
        })
    }

    /// Return the opaque (gbuffer) pipeline for a draw. `crossfade` selects the
    /// `LOD_CROSSFADE` shader variant; `double_sided` selects the cull-disabled
    /// variant so back faces of double-sided materials are rasterized.
    pub fn opaque_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.opaque_pipeline,
            (true, false) => &self.opaque_pipeline_crossfade,
            (false, true) => &self.opaque_pipeline_double_sided,
            (true, true) => &self.opaque_pipeline_crossfade_double_sided,
        }
    }

    /// Return the transparent (forward) pipeline. See [`Self::opaque_pipeline`]
    /// for the `crossfade` / `double_sided` flag semantics.
    pub fn transparent_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.transparent_pipeline,
            (true, false) => &self.transparent_pipeline_crossfade,
            (false, true) => &self.transparent_pipeline_double_sided,
            (true, true) => &self.transparent_pipeline_crossfade_double_sided,
        }
    }

    /// Return the forward-opaque pipeline for an extension-lobe PBR draw. See
    /// [`Self::opaque_pipeline`] for the `crossfade` / `double_sided` flag
    /// semantics.
    pub fn forward_opaque_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.forward_opaque_pipeline,
            (true, false) => &self.forward_opaque_pipeline_crossfade,
            (false, true) => &self.forward_opaque_pipeline_double_sided,
            (true, true) => &self.forward_opaque_pipeline_crossfade_double_sided,
        }
    }

    /// Return the forward-transmissive pipeline for a transmission-lobe PBR
    /// draw. See [`Self::opaque_pipeline`] for the `crossfade` /
    /// `double_sided` flag semantics.
    pub fn forward_transmissive_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.forward_transmissive_pipeline,
            (true, false) => &self.forward_transmissive_pipeline_crossfade,
            (false, true) => &self.forward_transmissive_pipeline_double_sided,
            (true, true) => &self.forward_transmissive_pipeline_crossfade_double_sided,
        }
    }
}
