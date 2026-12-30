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
    /// Optional MRT variant: specular/emissive and diffuse irradiance.
    pub split_pipeline: acacia_gpu::api::RenderPipeline,
    /// The lighting group variant the pipeline binds at group 1.
    pub variant: LightingVariant,
    /// The G-buffer textures, sampler, depth, model target and receiver table
    /// (group 2).
    pub gbuffer_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// Single-element zeroed fallback bound at group 2 binding 7 when no
    /// [`acacia_render3d::InstanceTable`] GPU buffer exists.
    pub placeholder_instances: acacia_gpu::api::Buffer,
    /// The layouts the pipeline was built with, kept to rebuild it.
    pub layouts: ForwardPipelineLayouts,
    /// The targets the pipeline draws into.
    pub target: PipelineTarget,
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
        let gbuffer_texture = |binding| acacia_rhi::BindGroupLayoutEntry {
            binding,
            visibility: acacia_rhi::ShaderStages::FRAGMENT,
            ty: acacia_rhi::BindingType::Texture {
                sample_type: if binding < 3 {
                    acacia_rhi::TextureSampleType::Uint
                } else {
                    acacia_rhi::TextureSampleType::Float { filterable: true }
                },
                view_dimension: acacia_rhi::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let gbuffer_bg_layout = gpu.create_bind_group_layout(
            &acacia_rhi::BindGroupLayoutDescriptor::new(vec![
                // 0-3: albedo, normal, metallic-roughness, emissive
                gbuffer_texture(0),
                gbuffer_texture(1),
                gbuffer_texture(2),
                gbuffer_texture(3),
                acacia_rhi::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: acacia_rhi::ShaderStages::FRAGMENT,
                    ty: acacia_rhi::BindingType::Sampler(acacia_rhi::SamplerBindingType::Filtering),
                    count: None,
                },
                // 5: the single-sampled depth, which positions each pixel
                acacia_rhi::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: acacia_rhi::ShaderStages::FRAGMENT,
                    ty: acacia_rhi::BindingType::Texture {
                        sample_type: acacia_rhi::TextureSampleType::Depth,
                        view_dimension: acacia_rhi::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // 6: the model target, which names each pixel's extension
                acacia_rhi::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: acacia_rhi::ShaderStages::FRAGMENT,
                    ty: acacia_rhi::BindingType::Texture {
                        sample_type: acacia_rhi::TextureSampleType::Uint,
                        view_dimension: acacia_rhi::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // 7: persistent instance table for receiver GI index and layers
                acacia_rhi::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: acacia_rhi::ShaderStages::FRAGMENT,
                    ty: acacia_rhi::BindingType::Buffer {
                        ty: acacia_rhi::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ])
            .with_label("gbuffer_textures"),
        )?;

        let placeholder_record: [acacia_render3d::InstanceData; 1] = [bytemuck::Zeroable::zeroed()];
        let placeholder_instances = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("deferred_placeholder_instances"),
            contents: bytemuck::bytes_of(&placeholder_record),
            usage: acacia_rhi::BufferUsages::STORAGE,
        })?;

        let variant = layouts.lighting.variant(gpu, GBUFFER_TEXTURES, true);
        let mut defines = BTreeSet::new();
        if variant.shadowed() {
            defines.insert("HAS_SHADOWS".to_string());
        }
        if variant.cookies() {
            defines.insert("HAS_COOKIES".to_string());
        }
        if variant.reflections() {
            defines.insert("HAS_SSR".to_string());
        }
        let package = crate::shader_package::variant(shaders, "pbr_deferred_lighting", defines.clone())?;
        let shader_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("deferred_lighting_shader"),
            package: &package,
        })?;
        let pipeline_layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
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
            target,
            false,
        )?;
        defines.insert("HAS_SSS_SPLIT".to_string());
        let split_package = crate::shader_package::variant(shaders, "pbr_deferred_lighting", defines)?;
        let split_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("deferred_lighting_split_shader"),
            package: &split_package,
        })?;
        let split_pipeline = Self::create_pipeline(
            gpu,
            "deferred_lighting_split",
            &pipeline_layout,
            &split_module,
            target,
            true,
        )?;

        Ok(Self {
            pipeline,
            split_pipeline,
            variant,
            gbuffer_bg_layout,
            placeholder_instances,
            layouts,
            target,
        })
    }

    /// The pipeline rebuilt for the targets of `target_settings`, binding
    /// the same camera and lighting layouts.
    pub fn retargeted(
        self,
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let layouts = self.layouts;
        // The stale pipelines go before their replacements are built.
        drop(self);
        Self::new(gpu, shaders, bind_groups, layouts, target_settings)
    }

    fn create_pipeline(
        gpu: &GpuDevice,
        label: &'static str,
        layout: &acacia_gpu::api::PipelineLayout,
        shader_module: &acacia_gpu::api::ShaderModule,
        target: PipelineTarget,
        split: bool,
    ) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
        let color = Some(acacia_rhi::ColorTargetState {
            format: target.hdr_format,
            blend: None,
            write_mask: acacia_rhi::ColorWrites::ALL,
        });
        let targets = [color, color];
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
                targets: &targets[..if split { 2 } else { 1 }],
                compilation_options: Default::default(),
            }),
            primitive: acacia_rhi::PrimitiveState {
                topology: acacia_rhi::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            // Single-sampled, the pass samples the depth it would test
            // against, so it attaches none and discards the far plane.
            depth_stencil: (target.sample_count > 1).then(|| lighting_depth_stencil(target.depth_format)),
            // The pass draws into `hdr` at the sample count of the depth the
            // gbuffer pass writes. Each pixel is shaded once, from the
            // resolved gbuffer, into the samples its geometry covers.
            multisample: acacia_rhi::MultisampleState {
                count: target.sample_count,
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
pub(super) fn lighting_depth_stencil(depth_format: acacia_rhi::TextureFormat) -> acacia_rhi::DepthStencilState {
    acacia_rhi::DepthStencilState {
        format: depth_format,
        depth_write_enabled: Some(false),
        depth_compare: Some(acacia_core::CompareFunction::Greater),
        stencil: acacia_rhi::StencilState::default(),
        bias: acacia_rhi::DepthBiasState::default(),
    }
}

// Compile-time size assertion (must match WGSL layout: 208 bytes).
// 96-byte metallic-roughness core + an 80-byte lobe block (five 16-byte
// std140 slots) + the 16-byte shading model slot + the 16-byte eye slot, in
// lockstep with `pbr/gbuffer_material.wgsl`.
const _: () = assert!(std::mem::size_of::<PbrMaterialUniforms>() == 208);
