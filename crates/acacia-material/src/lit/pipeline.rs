use super::*;
use acacia_shader::{ShaderError, ShaderLibrary};

/// ECS resource holding forward lit render pipeline variants.
///
/// Each (alpha-mode, forward-plus) combination compiles a baseline variant and
/// an `LOD_CROSSFADE`-enabled variant. Per-draw selection chooses between them
/// from the instance crossfade state.
pub struct LitPipelineRes {
    pub opaque_pipeline: acacia_gpu::api::RenderPipeline,
    pub cutoff_pipeline: acacia_gpu::api::RenderPipeline,
    pub blend_pipeline: acacia_gpu::api::RenderPipeline,
    pub forward_plus_opaque_pipeline: acacia_gpu::api::RenderPipeline,
    pub forward_plus_cutoff_pipeline: acacia_gpu::api::RenderPipeline,
    pub forward_plus_blend_pipeline: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::opaque_pipeline`].
    pub opaque_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::cutoff_pipeline`].
    pub cutoff_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::blend_pipeline`].
    pub blend_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::forward_plus_opaque_pipeline`].
    pub forward_plus_opaque_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::forward_plus_cutoff_pipeline`].
    pub forward_plus_cutoff_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::forward_plus_blend_pipeline`].
    pub forward_plus_blend_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    pub forward_plus_bg_layout: acacia_gpu::api::BindGroupLayout,
    pub camera_bg_layout: BindGroupLayoutHandle,
    pub light_bg_layout: BindGroupLayoutHandle,
    pub model_bg_layout: BindGroupLayoutHandle,
    pub material_bg_layout: BindGroupLayoutHandle,
    pub instance_bg_layout: BindGroupLayoutHandle,
    /// Empty bind group bound on the GPU-driven lit path at the layout slots the
    /// GPU-driven lit shader does not read (group 2 model, group 5 forward-plus).
    /// Bound only to satisfy wgpu's "all layout slots bound" rule.
    pub empty_bg: acacia_gpu::api::BindGroup,
    /// Raw group-4 layout (instances + visible_indices) for the GPU-driven lit
    /// pipeline, kept so the draw loop can build the inline group-4 bind group
    /// from graph-resolved buffers at execute time. Identical in shape to the
    /// unlit path's `gpu_driven_instance_bgl`.
    pub gpu_driven_instance_bgl: acacia_gpu::api::BindGroupLayout,
    /// GPU-driven + BINDLESS lit pipeline (slice 5). Compiled from the lit
    /// shader with `GPU_DRIVEN_INSTANCING` + `BINDLESS`; samples each instance's
    /// albedo + per-material params (base_color / tiling / offset / alpha_cutoff
    /// / shininess / has_texture) from a dedicated group-6 bindless array, and
    /// runs Blinn-Phong over the group-1 light buffer EXACTLY as the legacy
    /// (NON-Forward+) lit fragment does. Selected by the `OpaqueUnlitFeature`
    /// lit sub-pass GPU-driven branch when a `LitGpuDrivenState` +
    /// `BindlessTextures` are present. `None` when the adapter lacks the bindless
    /// features, so the lit GPU-driven path is simply never taken there (the
    /// producer also gates on it). Group 5 is the empty layout (Forward+ is never
    /// combined with this path); group 6 is the bindless array.
    pub bindless_pipeline: Option<acacia_gpu::api::RenderPipeline>,
    /// Group-6 layout the lit bindless pipeline was built with (capacity
    /// `DEFAULT_BINDLESS_CAPACITY`). A `BindlessTextures` of the same capacity is
    /// layout-compatible. `None` mirrors `bindless_pipeline`.
    pub bindless_textures_bgl: Option<acacia_gpu::api::BindGroupLayout>,
}

impl Resource for LitPipelineRes {}

impl LitPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &mut BindGroupStore,
        camera_bg_layout: BindGroupLayoutHandle,
        light_bg_layout: BindGroupLayoutHandle,
        model_bg_layout: BindGroupLayoutHandle,
        instance_bg_layout: BindGroupLayoutHandle,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let hdr_format = target_settings.hdr_format;
        let depth_format = target_settings.depth_format;
        let sample_count = target_settings.sample_count;
        let material_bg_layout = LitMaterial::bind_group_layout(gpu, bind_groups);

        let shader_package = crate::shader_package::fixed(shaders, "lit_forward")?;
        let shader_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("lit_shader"),
            package: &shader_package,
        })?;
        let mut forward_plus_defines = BTreeSet::new();
        forward_plus_defines.insert("FORWARD_PLUS".to_string());
        let forward_plus_package =
            crate::shader_package::variant(shaders, "lit_forward", forward_plus_defines)?;
        let forward_plus_shader_module =
            gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("lit_forward_plus_shader"),
                package: &forward_plus_package,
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

        let mut forward_plus_crossfade_defines = BTreeSet::new();
        forward_plus_crossfade_defines.insert("FORWARD_PLUS".to_string());
        forward_plus_crossfade_defines.insert("LOD_CROSSFADE".to_string());
        let forward_plus_crossfade_package =
            crate::shader_package::variant(shaders, "lit_forward", forward_plus_crossfade_defines)?;
        let forward_plus_crossfade_shader_module =
            gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("lit_forward_plus_shader_crossfade"),
                package: &forward_plus_crossfade_package,
            })?;

        let camera_layout = bind_groups.get_layout(camera_bg_layout).unwrap();
        let light_layout = bind_groups.get_layout(light_bg_layout).unwrap();
        let model_layout = bind_groups.get_layout(model_bg_layout).unwrap();
        let material_layout = bind_groups.get_layout(material_bg_layout).unwrap();
        let instance_layout = bind_groups.get_layout(instance_bg_layout).unwrap();
        let forward_plus_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("forward_plus_lighting"),
                entries: &[
                    forward_plus_storage_entry(0),
                    forward_plus_storage_entry(1),
                    forward_plus_storage_entry(2),
                ],
            })?;

        // The instance buffer lives at @group(4); forward-plus storage layouts
        // are at @group(5) in the WGSL so they don't collide with the shared
        // instance buffer binding used by every PBR/Lit/Stylized/Unlit shader.
        let pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("lit_pipeline"),
                bind_group_layouts: &[
                    Some(camera_layout),
                    Some(light_layout),
                    Some(model_layout),
                    Some(material_layout),
                    Some(instance_layout),
                ],
                immediate_size: 0,
            })?;
        let forward_plus_pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("lit_forward_plus_pipeline"),
                bind_group_layouts: &[
                    Some(camera_layout),
                    Some(light_layout),
                    Some(model_layout),
                    Some(material_layout),
                    Some(instance_layout),
                    Some(&forward_plus_bg_layout),
                ],
                immediate_size: 0,
            })?;

        let vertex_layout = SurfaceVertex::layout();

        let make_pipeline =
            |label: &str,
             module: &acacia_gpu::api::ShaderModule,
             layout: &acacia_gpu::api::PipelineLayout,
             blend: Option<acacia_gpu::api::BlendState>,
             depth_write: bool|
             -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
                gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(layout),
                    vertex: acacia_gpu::api::VertexState {
                        module,
                        entry_point: Some("vs_main"),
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
        let forward_plus_opaque_pipeline = make_pipeline(
            "lit_forward_plus_opaque",
            &forward_plus_shader_module,
            &forward_plus_pipeline_layout,
            None,
            true,
        )?;
        let forward_plus_cutoff_pipeline = make_pipeline(
            "lit_forward_plus_cutoff",
            &forward_plus_shader_module,
            &forward_plus_pipeline_layout,
            None,
            true,
        )?;
        let forward_plus_blend_pipeline = make_pipeline(
            "lit_forward_plus_blend",
            &forward_plus_shader_module,
            &forward_plus_pipeline_layout,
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
        let forward_plus_opaque_pipeline_crossfade = make_pipeline(
            "lit_forward_plus_opaque_crossfade",
            &forward_plus_crossfade_shader_module,
            &forward_plus_pipeline_layout,
            None,
            true,
        )?;
        let forward_plus_cutoff_pipeline_crossfade = make_pipeline(
            "lit_forward_plus_cutoff_crossfade",
            &forward_plus_crossfade_shader_module,
            &forward_plus_pipeline_layout,
            None,
            true,
        )?;
        let forward_plus_blend_pipeline_crossfade = make_pipeline(
            "lit_forward_plus_blend_crossfade",
            &forward_plus_crossfade_shader_module,
            &forward_plus_pipeline_layout,
            Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
            false,
        )?;

        // --- GPU-driven + BINDLESS lit pipeline (slice 5) ---
        // The empty layout fills the GPU-driven lit pipeline's group-2 (model)
        // and group-5 (forward-plus) slots, which the GPU_DRIVEN_INSTANCING +
        // BINDLESS shader does not read. Groups 0/1/3/4/6 keep their indices.
        let empty_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("lit_empty"),
                entries: &[],
            })?;
        let empty_bg = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("lit_empty"),
            layout: &empty_layout,
            entries: &[],
        })?;

        // Two-binding group-4 (instances + visible_indices) for the GPU-driven
        // vertex shader, identical in shape to the unlit path's layout.
        let gpu_driven_instance_bgl =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("lit_instance_buffer_gpu_driven"),
                entries: &[
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::VERTEX,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: acacia_gpu::api::ShaderStages::VERTEX,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            })?;

        // Built only when the adapter advertises the bindless features (mirrors
        // the unlit path). Absent them, the lit GPU-driven path is never taken.
        let bindless_features = acacia_gpu::api::GraphicsFeatures::TEXTURE_BINDING_ARRAY
            | acacia_gpu::api::GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX
            | acacia_gpu::api::GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY;
        let (bindless_pipeline, bindless_textures_bgl) = if gpu
            .features()
            .contains(bindless_features)
        {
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

            // Group-6 layout: the bindless albedo array + sampler + per-slot
            // params. Built with the SAME descriptor
            // `BindlessTextures::with_capacity` uses (capacity
            // DEFAULT_BINDLESS_CAPACITY), so a registry of that capacity
            // produces a layout-compatible bind group.
            let bindless_textures_bgl =
                gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                    label: Some("lit_bindless_textures"),
                    entries: &[
                        acacia_gpu::api::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                            ty: acacia_gpu::api::BindingType::Texture {
                                sample_type: acacia_gpu::api::TextureSampleType::Float {
                                    filterable: true,
                                },
                                view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: Some(
                                std::num::NonZeroU32::new(
                                    crate::bindless::DEFAULT_BINDLESS_CAPACITY,
                                )
                                .expect("capacity >= 1"),
                            ),
                        },
                        acacia_gpu::api::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                            ty: acacia_gpu::api::BindingType::Sampler(
                                acacia_gpu::api::SamplerBindingType::Filtering,
                            ),
                            count: None,
                        },
                        acacia_gpu::api::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                            ty: acacia_gpu::api::BindingType::Buffer {
                                ty: acacia_gpu::api::BufferBindingType::Storage { read_only: true },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                })?;

            // Pipeline layout slots: 0 camera, 1 light, 2 empty (model
            // unused), 3 material (dummy; bindless reads params from group 6),
            // 4 instances+visible, 5 empty (Forward+ unused on this path), 6
            // bindless array. `max_bind_groups >= 7` so slot 6 is available.
            let bindless_pipeline_layout =
                gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                    label: Some("lit_pipeline_bindless"),
                    bind_group_layouts: &[
                        Some(camera_layout),
                        Some(light_layout),
                        Some(&empty_layout),
                        Some(material_layout),
                        Some(&gpu_driven_instance_bgl),
                        Some(&empty_layout),
                        Some(&bindless_textures_bgl),
                    ],
                    immediate_size: 0,
                })?;

            let pipeline =
                gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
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
            opaque_pipeline,
            cutoff_pipeline,
            blend_pipeline,
            forward_plus_opaque_pipeline,
            forward_plus_cutoff_pipeline,
            forward_plus_blend_pipeline,
            opaque_pipeline_crossfade,
            cutoff_pipeline_crossfade,
            blend_pipeline_crossfade,
            forward_plus_opaque_pipeline_crossfade,
            forward_plus_cutoff_pipeline_crossfade,
            forward_plus_blend_pipeline_crossfade,
            forward_plus_bg_layout,
            camera_bg_layout,
            light_bg_layout,
            model_bg_layout,
            material_bg_layout,
            instance_bg_layout,
            empty_bg,
            gpu_driven_instance_bgl,
            bindless_pipeline,
            bindless_textures_bgl,
        })
    }

    pub fn pipeline_for(&self, alpha_mode: AlphaMode) -> &acacia_gpu::api::RenderPipeline {
        self.pipeline_for_mode(alpha_mode, false)
    }

    pub fn pipeline_for_mode(
        &self,
        alpha_mode: AlphaMode,
        forward_plus: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        self.pipeline_for_mode_with_crossfade(alpha_mode, forward_plus, false)
    }

    /// Pick the pipeline matching the given `alpha_mode`, `forward_plus`, and
    /// `crossfade` flags. Pass `crossfade = true` to select the
    /// `LOD_CROSSFADE`-enabled variant.
    pub fn pipeline_for_mode_with_crossfade(
        &self,
        alpha_mode: AlphaMode,
        forward_plus: bool,
        crossfade: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        match (alpha_mode, forward_plus, crossfade) {
            (AlphaMode::Opaque, true, true) => &self.forward_plus_opaque_pipeline_crossfade,
            (AlphaMode::Cutoff(_), true, true) => &self.forward_plus_cutoff_pipeline_crossfade,
            (AlphaMode::Blend, true, true) => &self.forward_plus_blend_pipeline_crossfade,
            (AlphaMode::Opaque, true, false) => &self.forward_plus_opaque_pipeline,
            (AlphaMode::Cutoff(_), true, false) => &self.forward_plus_cutoff_pipeline,
            (AlphaMode::Blend, true, false) => &self.forward_plus_blend_pipeline,
            (AlphaMode::Opaque, false, true) => &self.opaque_pipeline_crossfade,
            (AlphaMode::Cutoff(_), false, true) => &self.cutoff_pipeline_crossfade,
            (AlphaMode::Blend, false, true) => &self.blend_pipeline_crossfade,
            (AlphaMode::Opaque, false, false) => &self.opaque_pipeline,
            (AlphaMode::Cutoff(_), false, false) => &self.cutoff_pipeline,
            (AlphaMode::Blend, false, false) => &self.blend_pipeline,
        }
    }
}

fn forward_plus_storage_entry(binding: u32) -> acacia_gpu::api::BindGroupLayoutEntry {
    acacia_gpu::api::BindGroupLayoutEntry {
        binding,
        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
        ty: acacia_gpu::api::BindingType::Buffer {
            ty: acacia_gpu::api::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

// Compile-time size assertion (must match WGSL layout: 48 bytes)
const _: () = assert!(std::mem::size_of::<LitMaterialUniforms>() == 48);
