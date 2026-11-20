use super::*;
use crate::lighting_group::LightingLayouts;
use crate::retarget::PipelineTarget;
use acacia_gpu::pipeline_cache::RenderPipelineRequest;
use acacia_shader::{ShaderError, ShaderLibrary};

/// ECS resource holding forward lit pipeline requests and their layouts.
///
/// Each alpha mode has a baseline recipe and an `LOD_CROSSFADE`-enabled
/// recipe. Per-draw selection chooses between them from the instance
/// crossfade state.
pub struct LitPipelineRes {
    gpu: GpuDevice,
    opaque_pipeline: RenderPipelineRequest,
    cutoff_pipeline: RenderPipelineRequest,
    blend_pipeline: RenderPipelineRequest,
    /// Crossfade-enabled variant of [`Self::opaque_pipeline`].
    opaque_pipeline_crossfade: RenderPipelineRequest,
    /// Crossfade-enabled variant of [`Self::cutoff_pipeline`].
    cutoff_pipeline_crossfade: RenderPipelineRequest,
    /// Crossfade-enabled variant of [`Self::blend_pipeline`].
    blend_pipeline_crossfade: RenderPipelineRequest,
    pub camera_bg_layout: BindGroupLayoutHandle,
    pub media_camera_bg_layout: BindGroupLayoutHandle,
    /// Every lit pipeline binds the lights variant of the lighting group and
    /// shades the lights its pixel's cluster lists.
    pub lighting: LightingLayouts,
    pub model_bg_layout: BindGroupLayoutHandle,
    pub material_bg_layout: BindGroupLayoutHandle,
    /// Raw group-2 layout (instances + visible_indices) for the GPU-driven lit
    /// pipeline, kept so the draw loop can build the inline group-2 bind group
    /// from graph-resolved buffers at execute time. Identical in shape to the
    /// unlit path's `gpu_driven_instance_bgl`.
    pub gpu_driven_instance_bgl: acacia_gpu::api::BindGroupLayout,
    /// GPU-driven + BINDLESS lit pipeline (slice 5). Compiled from the lit
    /// shader with `GPU_DRIVEN_INSTANCING` + `BINDLESS`; samples each instance's
    /// albedo + per-material params (base_color / tiling / offset / alpha_cutoff
    /// / shininess / has_texture) from a dedicated group-3 bindless array, and
    /// runs Blinn-Phong over the group-1 light list EXACTLY as the legacy lit
    /// fragment does. Selected by the `OpaqueUnlitFeature`
    /// lit sub-pass GPU-driven branch when a `LitGpuDrivenState` +
    /// `BindlessTextures` are present. `None` when the adapter lacks the bindless
    /// features, so the lit GPU-driven path is simply never taken there (the
    /// producer also gates on it). Bindless materials occupy group 3.
    bindless_pipeline: Option<RenderPipelineRequest>,
    /// Group-3 layout the lit bindless pipeline was built with (capacity
    /// `DEFAULT_BINDLESS_CAPACITY`). A `BindlessTextures` of the same capacity is
    /// layout-compatible. `None` mirrors `bindless_pipeline`.
    pub bindless_textures_bgl: Option<acacia_gpu::api::BindGroupLayout>,
    /// The targets the pipelines above draw into.
    pub target: PipelineTarget,
    static_pipelines: [RenderPipelineRequest; 2],
}

impl Resource for LitPipelineRes {}

impl LitPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &mut BindGroupStore,
        layouts: ForwardPipelineLayouts,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let material_bg_layout = LitMaterial::bind_group_layout(gpu, bind_groups);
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
        self,
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let layouts = ForwardPipelineLayouts {
            camera_bg_layout: self.camera_bg_layout,
            media_camera_bg_layout: self.media_camera_bg_layout,
            lighting: self.lighting,
            model_bg_layout: self.model_bg_layout,
        };
        let material_bg_layout = self.material_bg_layout;
        // The stale pipelines go before their replacements are built.
        drop(self);
        Self::build(
            gpu,
            shaders,
            bind_groups,
            layouts,
            material_bg_layout,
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

        let shader_package = crate::shader_package::fixed(shaders, "lit_forward")?;
        let shader_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("lit_shader"),
            package: &shader_package,
        })?;

        let mut crossfade_defines = BTreeSet::new();
        crossfade_defines.insert("LOD_CROSSFADE".to_string());
        let crossfade_package =
            crate::shader_package::variant(shaders, "lit_forward", crossfade_defines)?;
        let crossfade_shader_module =
            gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("lit_shader_crossfade"),
                package: &crossfade_package,
            })?;

        let camera_layout = bind_groups.get_layout(layouts.camera_bg_layout).unwrap();
        let light_layout = bind_groups.get_layout(layouts.lighting.lights)?;
        let model_layout = bind_groups.get_layout(layouts.model_bg_layout).unwrap();
        let material_layout = bind_groups.get_layout(material_bg_layout).unwrap();
        let pipeline_layout = crate::binding_layouts::GeometryLayouts {
            camera: camera_layout,
            scene: light_layout,
            model: model_layout,
            material: material_layout,
        }
        .create(gpu, "lit_pipeline")?;

        let media_camera = bind_groups.get_layout(layouts.media_camera_bg_layout)?;
        let media_layout = crate::binding_layouts::GeometryLayouts {
            camera: media_camera,
            scene: light_layout,
            model: model_layout,
            material: material_layout,
        }
        .create(gpu, "transparent vertex media")?;

        let vertex_layout = SurfaceVertex::layout();

        let make_pipeline = |label: &str,
                             module: &acacia_gpu::api::ShaderModule,
                             layout: &acacia_gpu::api::PipelineLayout,
                             blend: Option<acacia_gpu::api::BlendState>,
                             depth_write: bool|
         -> Result<RenderPipelineRequest, acacia_gpu::GpuError> {
            RenderPipelineRequest::new(&acacia_gpu::api::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(if blend.is_some() {
                    &media_layout
                } else {
                    layout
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
                    cull_mode: Some(acacia_gpu::api::Face::Back),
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

        let opaque_pipeline =
            make_pipeline("lit_opaque", &shader_module, &pipeline_layout, None, true)?;
        let cutoff_pipeline =
            make_pipeline("lit_cutoff", &shader_module, &pipeline_layout, None, true)?;
        let blend_pipeline = make_pipeline(
            "lit_blend",
            &shader_module,
            &pipeline_layout,
            Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
            false,
        )?;

        let opaque_pipeline_crossfade = make_pipeline(
            "lit_opaque_crossfade",
            &crossfade_shader_module,
            &pipeline_layout,
            None,
            true,
        )?;
        let cutoff_pipeline_crossfade = make_pipeline(
            "lit_cutoff_crossfade",
            &crossfade_shader_module,
            &pipeline_layout,
            None,
            true,
        )?;
        let blend_pipeline_crossfade = make_pipeline(
            "lit_blend_crossfade",
            &crossfade_shader_module,
            &pipeline_layout,
            Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
            false,
        )?;

        let package = crate::shader_package::variant(
            shaders,
            "lit_forward",
            BTreeSet::from(["STORAGE_INSTANCES".to_string()]),
        )?;
        let storage_module =
            gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("lit_static_instances"),
                package: &package,
            })?;
        let static_pipelines = [
            make_pipeline(
                "lit_static_opaque",
                &storage_module,
                &pipeline_layout,
                None,
                true,
            )?,
            make_pipeline(
                "lit_static_cutoff",
                &storage_module,
                &pipeline_layout,
                None,
                true,
            )?,
        ];

        // --- GPU-driven + BINDLESS lit pipeline (slice 5) ---
        // The instance layout fills the GPU-driven lit pipeline's group 2 in
        // place of the model group, and the bindless textures group 3.
        let gpu_driven_instance_bgl =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("lit_instance_buffer_gpu_driven"),
                entries: &crate::binding_layouts::instance_entries(true),
            })?;

        // Built only when the adapter advertises the bindless features (mirrors
        // the unlit path). Absent them, the lit GPU-driven path is never taken.
        let bindless_features = acacia_gpu::api::GraphicsFeatures::TEXTURE_BINDING_ARRAY
            | acacia_gpu::api::GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX
            | acacia_gpu::api::GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY;
        let (bindless_pipeline, bindless_textures_bgl) =
            if gpu.features().contains(bindless_features) {
                let mut bindless_defines = BTreeSet::new();
                bindless_defines.insert("GPU_DRIVEN_INSTANCING".to_string());
                bindless_defines.insert("BINDLESS".to_string());
                let bindless_package =
                    crate::shader_package::variant(shaders, "lit_forward", bindless_defines)?;
                let bindless_shader_module =
                    gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                        label: Some("lit_shader_bindless"),
                        package: &bindless_package,
                    })?;

                // Retain this layout for both the pipeline and its material registry.
                let bindless_textures_bgl =
                    gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                        label: Some("lit_bindless_textures"),
                        entries: &crate::binding_layouts::bindless_entries(
                            crate::bindless::DEFAULT_BINDLESS_CAPACITY,
                        ),
                    })?;

                let bindless_pipeline_layout = crate::binding_layouts::GeometryLayouts {
                    camera: camera_layout,
                    scene: light_layout,
                    model: &gpu_driven_instance_bgl,
                    material: &bindless_textures_bgl,
                }
                .create(gpu, "lit_pipeline_bindless")?;

                let pipeline =
                    RenderPipelineRequest::new(&acacia_gpu::api::RenderPipelineDescriptor {
                        label: Some("lit_bindless"),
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
            opaque_pipeline_crossfade,
            cutoff_pipeline_crossfade,
            blend_pipeline_crossfade,
            camera_bg_layout: layouts.camera_bg_layout,
            media_camera_bg_layout: layouts.media_camera_bg_layout,
            lighting: layouts.lighting,
            model_bg_layout: layouts.model_bg_layout,
            material_bg_layout,
            gpu_driven_instance_bgl,
            bindless_pipeline,
            bindless_textures_bgl,
            target,
        })
    }

    pub(crate) fn static_pipeline_for(
        &self,
        alpha_mode: AlphaMode,
    ) -> Result<Option<acacia_gpu::api::RenderPipeline>, acacia_gpu::GpuError> {
        let alpha = match alpha_mode {
            AlphaMode::Opaque => 0,
            AlphaMode::Cutoff(_) => 1,
            AlphaMode::Blend => return Ok(None),
        };
        self.static_pipelines[alpha].resolve(&self.gpu).map(Some)
    }

    pub fn pipeline_for(
        &self,
        alpha_mode: AlphaMode,
    ) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
        self.pipeline_for_with_crossfade(alpha_mode, false)
    }

    /// Pick the pipeline matching the alpha mode and LOD crossfade state.
    pub fn pipeline_for_with_crossfade(
        &self,
        alpha_mode: AlphaMode,
        crossfade: bool,
    ) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
        let request = match (alpha_mode, crossfade) {
            (AlphaMode::Opaque, true) => &self.opaque_pipeline_crossfade,
            (AlphaMode::Cutoff(_), true) => &self.cutoff_pipeline_crossfade,
            (AlphaMode::Blend, true) => &self.blend_pipeline_crossfade,
            (AlphaMode::Opaque, false) => &self.opaque_pipeline,
            (AlphaMode::Cutoff(_), false) => &self.cutoff_pipeline,
            (AlphaMode::Blend, false) => &self.blend_pipeline,
        };
        request.resolve(&self.gpu)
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

// Compile-time size assertion (must match WGSL layout: 48 bytes)
const _: () = assert!(std::mem::size_of::<LitMaterialUniforms>() == 48);
