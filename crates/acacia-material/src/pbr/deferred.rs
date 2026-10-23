use super::*;
use crate::lighting_group::LightingVariant;
use crate::retarget::PipelineTarget;
use acacia_shader::{ShaderError, ShaderLibrary};

/// ECS resource holding the deferred lighting fullscreen pipeline.
///
/// The pass binds the camera at group 0, the lighting group at 1 (the
/// variant the device fits, see
/// [`crate::lighting_group::LightingLayouts::variant`]) and the
/// G-buffer at 2. The `HAS_SHADOWS` build of `lighting.wgsl` backs the
/// shadowed variant.
pub struct DeferredLightingPipelineRes {
    pub pipeline: acacia_gpu::api::RenderPipeline,
    /// The lighting group variant the pipeline binds at group 1.
    pub variant: LightingVariant,
    /// The G-buffer textures, sampler, depth and model target (group 2).
    pub gbuffer_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// The layouts the pipeline was built with, kept to rebuild it.
    pub layouts: ForwardPipelineLayouts,
    /// The targets the pipeline draws into.
    pub target: PipelineTarget,
    /// The IBL parameters the IBL variants read.
    pub(crate) ibl_params: acacia_gpu::StreamedBuffer,
}

impl Resource for DeferredLightingPipelineRes {}

/// Textures the deferred pass samples besides the lighting group: five
/// G-buffer targets and the depth.
const GBUFFER_TEXTURES: u32 = 6;

impl DeferredLightingPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        layouts: ForwardPipelineLayouts,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let target = PipelineTarget::of(target_settings);
        let gbuffer_texture = |binding| acacia_gpu::api::BindGroupLayoutEntry {
            binding,
            visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
            ty: acacia_gpu::api::BindingType::Texture {
                sample_type: acacia_gpu::api::TextureSampleType::Float { filterable: true },
                view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let gbuffer_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("gbuffer_textures"),
                entries: &[
                    // 0-3: albedo, normal, metallic-roughness, emissive
                    gbuffer_texture(0),
                    gbuffer_texture(1),
                    gbuffer_texture(2),
                    gbuffer_texture(3),
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    // 5: the single-sampled depth, which positions each pixel
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Depth,
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // 6: the model target, which names each pixel's extension
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 6,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Uint,
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            })?;

        let variant = layouts.lighting.variant(gpu, GBUFFER_TEXTURES);
        let package = if variant == LightingVariant::Shadowed {
            let defines = BTreeSet::from(["HAS_SHADOWS".to_string()]);
            crate::shader_package::variant(shaders, "pbr_deferred_lighting", defines)?
        } else {
            crate::shader_package::fixed(shaders, "pbr_deferred_lighting")?
        };
        let shader_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("deferred_lighting_shader"),
            package: &package,
        })?;
        let pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("deferred_lighting_pipeline"),
                bind_group_layouts: &[
                    Some(bind_groups.get_layout(layouts.camera_bg_layout)?),
                    Some(bind_groups.get_layout(layouts.lighting.layout(variant))?),
                    Some(&gbuffer_bg_layout),
                ],
                immediate_size: 0,
            })?;
        let pipeline = Self::create_pipeline(
            gpu,
            "deferred_lighting",
            &pipeline_layout,
            &shader_module,
            target.hdr_format,
            target.depth_format,
            target.sample_count,
        )?;

        Ok(Self {
            pipeline,
            variant,
            gbuffer_bg_layout,
            layouts,
            target,
        })
    }

    /// The pipeline rebuilt for the targets of `target_settings`, binding
    /// the same camera and lighting layouts.
    pub fn retargeted(
        &self,
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        Self::new(gpu, shaders, bind_groups, self.layouts, target_settings)
    }

    fn create_pipeline(
        gpu: &GpuDevice,
        label: &'static str,
        layout: &acacia_gpu::api::PipelineLayout,
        shader_module: &acacia_gpu::api::ShaderModule,
        hdr_format: acacia_gpu::api::TextureFormat,
        depth_format: acacia_gpu::api::TextureFormat,
        sample_count: u32,
    ) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
        gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: acacia_gpu::api::VertexState {
                module: shader_module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(acacia_gpu::api::FragmentState {
                module: shader_module,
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
                ..Default::default()
            },
            // Single-sampled, the pass samples the depth it would test
            // against, so it attaches none and discards the far plane.
            depth_stencil: (sample_count > 1).then(|| lighting_depth_stencil(depth_format)),
            // The pass draws into `hdr` at the sample count of the depth the
            // gbuffer pass writes. Each pixel is shaded once, from the
            // resolved gbuffer, into the samples its geometry covers.
            multisample: acacia_gpu::api::MultisampleState {
                count: sample_count,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
    }
}

/// Depth state for the multisampled lighting pipelines. The fullscreen
/// triangle lies on the far plane, so Greater passes only for the samples the
/// gbuffer pass wrote a closer depth to; elsewhere the gbuffer holds the
/// camera's clear, which is no surface.
pub(super) fn lighting_depth_stencil(
    depth_format: acacia_gpu::api::TextureFormat,
) -> acacia_gpu::api::DepthStencilState {
    acacia_gpu::api::DepthStencilState {
        format: depth_format,
        depth_write_enabled: Some(false),
        depth_compare: Some(acacia_gpu::api::CompareFunction::Greater),
        stencil: acacia_gpu::api::StencilState::default(),
        bias: acacia_gpu::api::DepthBiasState::default(),
    }
}

// Compile-time size assertion (must match WGSL layout: 176 bytes).
// 96-byte metallic-roughness core + a 80-byte reserved lobe block (five 16-byte
// std140 slots). Growing this in lockstep with `pbr/gbuffer.wgsl` keeps the
// deferred output byte-identical because the appended bytes are all zero.
const _: () = assert!(std::mem::size_of::<PbrMaterialUniforms>() == 176);
