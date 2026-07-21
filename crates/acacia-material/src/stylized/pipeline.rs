use super::*;
use acacia_shader::{ShaderError, ShaderLibrary};

/// ECS resource holding stylized render pipeline variants.
///
/// Each alpha-mode pipeline is compiled as a baseline variant and an
/// `LOD_CROSSFADE`-enabled variant. Per-draw selection chooses between them
/// from the instance crossfade state.
pub struct StylizedPipelineRes {
    pub opaque_pipeline: acacia_gpu::api::RenderPipeline,
    pub cutoff_pipeline: acacia_gpu::api::RenderPipeline,
    pub blend_pipeline: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::opaque_pipeline`].
    pub opaque_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::cutoff_pipeline`].
    pub cutoff_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::blend_pipeline`].
    pub blend_pipeline_crossfade: acacia_gpu::api::RenderPipeline,
    pub material_bg_layout: BindGroupLayoutHandle,
    pub instance_bg_layout: BindGroupLayoutHandle,
    pub empty_bg: acacia_gpu::api::BindGroup,
}

impl Resource for StylizedPipelineRes {}

impl StylizedPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &mut BindGroupStore,
        camera_bg_layout: BindGroupLayoutHandle,
        model_bg_layout: BindGroupLayoutHandle,
        instance_bg_layout: BindGroupLayoutHandle,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let material_bg_layout = StylizedMaterial::bind_group_layout(gpu, bind_groups);
        let shader_package = crate::shader_package::fixed(shaders, "stylized_forward")?;
        let shader_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("stylized_shader"),
            package: &shader_package,
        })?;

        let mut crossfade_defines = BTreeSet::new();
        crossfade_defines.insert("LOD_CROSSFADE".to_string());
        let crossfade_package =
            crate::shader_package::variant(shaders, "stylized_forward", crossfade_defines)?;
        let crossfade_shader_module =
            gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("stylized_shader_crossfade"),
                package: &crossfade_package,
            })?;

        let camera_layout = bind_groups.get_layout(camera_bg_layout).unwrap();
        let model_layout = bind_groups.get_layout(model_bg_layout).unwrap();
        let material_layout = bind_groups.get_layout(material_bg_layout).unwrap();
        let instance_layout = bind_groups.get_layout(instance_bg_layout).unwrap();
        let empty_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("stylized_empty"),
                entries: &[],
            })?;
        let empty_bg = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("stylized_empty"),
            layout: &empty_bg_layout,
            entries: &[],
        })?;

        let pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("stylized_pipeline"),
                bind_group_layouts: &[
                    Some(camera_layout),
                    Some(&empty_bg_layout),
                    Some(model_layout),
                    Some(material_layout),
                    Some(instance_layout),
                ],
                immediate_size: 0,
            })?;

        let vertex_layout = SurfaceVertex::layout();

        let make_pipeline =
            |label: &str,
             module: &acacia_gpu::api::ShaderModule,
             blend: Option<acacia_gpu::api::BlendState>,
             depth_write: bool|
             -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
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
                        targets: &[Some(acacia_gpu::api::ColorTargetState {
                            format: target_settings.hdr_format,
                            blend,
                            write_mask: acacia_gpu::api::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: acacia_gpu::api::PrimitiveState {
                        topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
                        front_face: acacia_gpu::api::FrontFace::Ccw,
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(acacia_gpu::api::DepthStencilState {
                        format: target_settings.depth_format,
                        depth_write_enabled: Some(depth_write),
                        depth_compare: Some(acacia_gpu::api::CompareFunction::Less),
                        stencil: acacia_gpu::api::StencilState::default(),
                        bias: acacia_gpu::api::DepthBiasState::default(),
                    }),
                    multisample: acacia_gpu::api::MultisampleState {
                        count: target_settings.sample_count,
                        ..Default::default()
                    },
                    multiview_mask: None,
                    cache: None,
                })
            };

        Ok(Self {
            opaque_pipeline: make_pipeline("stylized_opaque", &shader_module, None, true)?,
            cutoff_pipeline: make_pipeline("stylized_cutoff", &shader_module, None, true)?,
            blend_pipeline: make_pipeline(
                "stylized_blend",
                &shader_module,
                Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
                false,
            )?,
            opaque_pipeline_crossfade: make_pipeline(
                "stylized_opaque_crossfade",
                &crossfade_shader_module,
                None,
                true,
            )?,
            cutoff_pipeline_crossfade: make_pipeline(
                "stylized_cutoff_crossfade",
                &crossfade_shader_module,
                None,
                true,
            )?,
            blend_pipeline_crossfade: make_pipeline(
                "stylized_blend_crossfade",
                &crossfade_shader_module,
                Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
                false,
            )?,
            material_bg_layout,
            instance_bg_layout,
            empty_bg,
        })
    }

    pub fn pipeline_for(&self, alpha_mode: AlphaMode) -> &acacia_gpu::api::RenderPipeline {
        self.pipeline_for_with_crossfade(alpha_mode, false)
    }

    /// Select a pipeline by `alpha_mode` with optional `LOD_CROSSFADE`. Pass
    /// `crossfade = true` to use the crossfade-enabled variant.
    pub fn pipeline_for_with_crossfade(
        &self,
        alpha_mode: AlphaMode,
        crossfade: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        match (alpha_mode, crossfade) {
            (AlphaMode::Opaque, false) => &self.opaque_pipeline,
            (AlphaMode::Cutoff(_), false) => &self.cutoff_pipeline,
            (AlphaMode::Blend, false) => &self.blend_pipeline,
            (AlphaMode::Opaque, true) => &self.opaque_pipeline_crossfade,
            (AlphaMode::Cutoff(_), true) => &self.cutoff_pipeline_crossfade,
            (AlphaMode::Blend, true) => &self.blend_pipeline_crossfade,
        }
    }
}

const _: () = assert!(std::mem::size_of::<StylizedMaterialUniforms>() == 128);
