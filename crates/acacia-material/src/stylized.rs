use std::any::Any;
use std::collections::BTreeSet;

use acacia_core::Asset;
use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferHandle,
    BufferStore, GpuDevice, Handle as GpuHandle, RuntimeTexture, SamplerCache, SamplerHandle,
    TextureHandle, TextureStore,
};
use acacia_image::Image;
use acacia_loader::Handle;
use acacia_render::RenderTargetSettings;
use acacia_shader::{preprocess, InMemorySourceProvider};

use crate::material::{
    AlphaMode, Material, MaterialGpuSignature, MaterialPipelineKind, MaterialTextureBindings,
    PBR_TEXTURE_BASE_COLOR,
};

/// Stylized toon material for anime and illustrative 3D assets.
#[derive(Debug, Clone)]
pub struct StylizedMaterial {
    pub base_color: [f32; 4],
    pub shade_color: [f32; 4],
    pub rim_color: [f32; 4],
    pub outline_color: [f32; 4],
    pub albedo_texture: Option<Handle<Image>>,
    pub albedo_runtime_texture: Option<GpuHandle<RuntimeTexture>>,
    pub normal_texture: Option<Handle<Image>>,
    pub shade_texture: Option<Handle<Image>>,
    pub shade_mask_texture: Option<Handle<Image>>,
    pub matcap_texture: Option<Handle<Image>>,
    pub matcap_mask_texture: Option<Handle<Image>>,
    pub alpha_mode: AlphaMode,
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
    pub shadow_strength: f32,
    pub shadow_threshold: f32,
    pub shadow_softness: f32,
    pub matcap_strength: f32,
    pub rim_strength: f32,
    pub rim_width: f32,
    pub outline_width: f32,
    pub double_sided: bool,
}

impl acacia_core::Resource for StylizedMaterial {}
impl Asset for StylizedMaterial {}

impl Material for StylizedMaterial {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn pipeline_kind(&self) -> MaterialPipelineKind {
        MaterialPipelineKind::Stylized
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }

    fn base_texture(&self) -> Option<&Handle<Image>> {
        self.albedo_texture.as_ref()
    }

    fn base_runtime_texture(&self) -> Option<GpuHandle<RuntimeTexture>> {
        self.albedo_runtime_texture
    }

    fn set_base_runtime_texture(&mut self, texture: Option<GpuHandle<RuntimeTexture>>) {
        self.albedo_runtime_texture = texture;
    }

    fn normal_texture(&self) -> Option<&Handle<Image>> {
        self.normal_texture.as_ref()
    }

    fn metallic_roughness_texture(&self) -> Option<&Handle<Image>> {
        self.shade_texture.as_ref()
    }

    fn occlusion_texture(&self) -> Option<&Handle<Image>> {
        self.shade_mask_texture.as_ref()
    }

    fn emissive_texture(&self) -> Option<&Handle<Image>> {
        self.matcap_texture.as_ref()
    }

    fn alpha_texture(&self) -> Option<&Handle<Image>> {
        self.matcap_mask_texture.as_ref()
    }

    fn gpu_signature_for_textures(
        &self,
        texture_bindings: &MaterialTextureBindings,
    ) -> MaterialGpuSignature {
        MaterialGpuSignature::new_with_texture_maps(
            MaterialPipelineKind::Stylized,
            self.alpha_mode,
            self.albedo_texture.as_ref().map(Handle::id),
            self.normal_texture.as_ref().map(Handle::id),
            self.shade_texture.as_ref().map(Handle::id),
            self.shade_mask_texture.as_ref().map(Handle::id),
            self.matcap_texture.as_ref().map(Handle::id),
            self.matcap_mask_texture.as_ref().map(Handle::id),
            self.albedo_runtime_texture.map(|texture| texture.to_bits()),
            texture_bindings.base_ready(),
            texture_bindings.versions[0],
            texture_bindings.ready_mask,
            texture_bindings.versions,
            &[
                self.base_color[0],
                self.base_color[1],
                self.base_color[2],
                self.base_color[3],
                self.shade_color[0],
                self.shade_color[1],
                self.shade_color[2],
                self.shade_color[3],
                self.rim_color[0],
                self.rim_color[1],
                self.rim_color[2],
                self.rim_color[3],
                self.outline_color[0],
                self.outline_color[1],
                self.outline_color[2],
                self.outline_color[3],
            ],
        )
        .with_texture_bindings(texture_bindings)
    }

    fn create_gpu_bind_group_with_textures(
        &self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        texture_bindings: MaterialTextureBindings,
    ) -> Option<(BufferHandle, BindGroupHandle)> {
        let uniforms = self.to_uniforms_with_texture_flags(texture_bindings.ready_mask);
        Some(Self::create_bind_group_raw_full(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            &uniforms,
            texture_bindings.base,
            texture_bindings.samplers[0],
            Some(texture_bindings.normal),
            Some(texture_bindings.emissive),
            Some(texture_bindings.metallic_roughness),
            Some(texture_bindings.occlusion),
            Some(texture_bindings.alpha),
        ))
    }
}

impl Default for StylizedMaterial {
    fn default() -> Self {
        Self {
            base_color: [1.0, 1.0, 1.0, 1.0],
            shade_color: [0.72, 0.68, 0.82, 1.0],
            rim_color: [0.85, 0.78, 1.0, 1.0],
            outline_color: [0.025, 0.023, 0.032, 1.0],
            albedo_texture: None,
            albedo_runtime_texture: None,
            normal_texture: None,
            shade_texture: None,
            shade_mask_texture: None,
            matcap_texture: None,
            matcap_mask_texture: None,
            alpha_mode: AlphaMode::Opaque,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            shadow_strength: 0.45,
            shadow_threshold: 0.55,
            shadow_softness: 0.08,
            matcap_strength: 0.0,
            rim_strength: 0.08,
            rim_width: 1.8,
            outline_width: 0.0,
            double_sided: true,
        }
    }
}

/// GPU-side uniform data for a stylized material.
/// Must match `StylizedMaterialUniforms` in `stylized/forward.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct StylizedMaterialUniforms {
    pub base_color: [f32; 4],
    pub shade_color: [f32; 4],
    pub rim_color: [f32; 4],
    pub outline_color: [f32; 4],
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
    pub alpha_cutoff: f32,
    pub shadow_strength: f32,
    pub shadow_threshold: f32,
    pub shadow_softness: f32,
    pub matcap_strength: f32,
    pub rim_strength: f32,
    pub rim_width: f32,
    pub outline_width: f32,
    pub texture_flags: u32,
    pub double_sided: u32,
    pub _padding: [u32; 2],
}

impl StylizedMaterial {
    pub fn to_uniforms(&self) -> StylizedMaterialUniforms {
        let texture_flags =
            if self.albedo_texture.is_some() || self.albedo_runtime_texture.is_some() {
                PBR_TEXTURE_BASE_COLOR
            } else {
                0
            };
        self.to_uniforms_with_texture_flags(texture_flags)
    }

    pub fn to_uniforms_with_texture_flags(&self, texture_flags: u32) -> StylizedMaterialUniforms {
        let alpha_cutoff = match self.alpha_mode {
            AlphaMode::Cutoff(c) => c,
            _ => 0.0,
        };
        StylizedMaterialUniforms {
            base_color: self.base_color,
            shade_color: self.shade_color,
            rim_color: self.rim_color,
            outline_color: self.outline_color,
            tiling: self.tiling,
            offset: self.offset,
            alpha_cutoff,
            shadow_strength: self.shadow_strength.max(0.0),
            shadow_threshold: self.shadow_threshold.clamp(0.0, 1.0),
            shadow_softness: self.shadow_softness.max(0.001),
            matcap_strength: self.matcap_strength.max(0.0),
            rim_strength: self.rim_strength.max(0.0),
            rim_width: self.rim_width.max(0.001),
            outline_width: self.outline_width.max(0.0),
            texture_flags,
            double_sided: u32::from(self.double_sided),
            _padding: [0; 2],
        }
    }

    pub fn uniforms_from_color(base_color: [f32; 4]) -> StylizedMaterialUniforms {
        let material = Self {
            base_color,
            ..Default::default()
        };
        material.to_uniforms_with_texture_flags(0)
    }

    pub fn bind_group_layout(
        gpu: &GpuDevice,
        bind_groups: &mut BindGroupStore,
    ) -> BindGroupLayoutHandle {
        bind_groups.create_layout(
            gpu,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("stylized_material"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    texture_entry(1),
                    sampler_entry(2),
                    texture_entry(3),
                    sampler_entry(4),
                    texture_entry(5),
                    sampler_entry(6),
                    texture_entry(7),
                    sampler_entry(8),
                    texture_entry(9),
                    sampler_entry(10),
                    texture_entry(11),
                    sampler_entry(12),
                ],
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_bind_group(
        &self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        texture_handle: TextureHandle,
        sampler_handle: SamplerHandle,
    ) -> (BufferHandle, BindGroupHandle) {
        let uniforms = self.to_uniforms();
        Self::create_bind_group_raw_full(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            &uniforms,
            texture_handle,
            sampler_handle,
            None,
            None,
            None,
            None,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_bind_group_raw_full(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        uniforms: &StylizedMaterialUniforms,
        albedo_texture: TextureHandle,
        sampler_handle: SamplerHandle,
        normal_texture: Option<TextureHandle>,
        matcap_texture: Option<TextureHandle>,
        shade_texture: Option<TextureHandle>,
        shade_mask_texture: Option<TextureHandle>,
        matcap_mask_texture: Option<TextureHandle>,
    ) -> (BufferHandle, BindGroupHandle) {
        let data = bytemuck::bytes_of(uniforms);
        let buffer =
            buffers.create_init(gpu, "stylized_material", data, wgpu::BufferUsages::UNIFORM);
        let normal_tex = normal_texture.unwrap_or(albedo_texture);
        let matcap_tex = matcap_texture.unwrap_or(albedo_texture);
        let shade_tex = shade_texture.unwrap_or(albedo_texture);
        let shade_mask_tex = shade_mask_texture.unwrap_or(albedo_texture);
        let matcap_mask_tex = matcap_mask_texture.unwrap_or(albedo_texture);

        let bind_group = bind_groups
            .create_group(
                gpu,
                layout,
                &[
                    BindGroupEntry::Buffer {
                        binding: 0,
                        handle: buffer,
                    },
                    BindGroupEntry::TextureView {
                        binding: 1,
                        handle: albedo_texture,
                    },
                    BindGroupEntry::Sampler {
                        binding: 2,
                        handle: sampler_handle,
                    },
                    BindGroupEntry::TextureView {
                        binding: 3,
                        handle: normal_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 4,
                        handle: sampler_handle,
                    },
                    BindGroupEntry::TextureView {
                        binding: 5,
                        handle: matcap_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 6,
                        handle: sampler_handle,
                    },
                    BindGroupEntry::TextureView {
                        binding: 7,
                        handle: shade_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 8,
                        handle: sampler_handle,
                    },
                    BindGroupEntry::TextureView {
                        binding: 9,
                        handle: shade_mask_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 10,
                        handle: sampler_handle,
                    },
                    BindGroupEntry::TextureView {
                        binding: 11,
                        handle: matcap_mask_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 12,
                        handle: sampler_handle,
                    },
                ],
                buffers,
                textures,
                samplers,
            )
            .expect("failed to create stylized material bind group");
        (buffer, bind_group)
    }

    pub fn shader_source() -> String {
        Self::shader_source_with_defines(&BTreeSet::new())
    }

    /// Preprocess the stylized forward shader with custom variant defines.
    pub fn shader_source_with_defines(defines: &BTreeSet<String>) -> String {
        let mut provider = InMemorySourceProvider::new();
        provider.insert(
            "shaders/common/uniforms.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/uniforms.wgsl")),
        );
        provider.insert(
            "shaders/common/vertex.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/vertex.wgsl")),
        );
        provider.insert(
            "shaders/common/instance.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/instance.wgsl")),
        );
        provider.insert(
            "shaders/common/noise.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/noise.wgsl")),
        );
        provider.insert(
            "shaders/common/lod_dither.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/lod_dither.wgsl")),
        );
        let root_source = include_str!(concat!(env!("OUT_DIR"), "/shaders/stylized/forward.wgsl"));
        let output = preprocess(
            "shaders/stylized/forward.wgsl",
            root_source,
            defines,
            &provider,
        )
        .expect("stylized shader preprocessing failed");
        output.wgsl
    }
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

/// ECS resource holding stylized render pipeline variants.
///
/// Each alpha-mode pipeline is compiled in two variants today: a baseline and
/// an `LOD_CROSSFADE`-enabled variant. Per-draw selection is wired in commit
/// 2.6; today both variants are built so the shader-variant cache is
/// exercised.
pub struct StylizedPipelineRes {
    pub opaque_pipeline: wgpu::RenderPipeline,
    pub cutoff_pipeline: wgpu::RenderPipeline,
    pub blend_pipeline: wgpu::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::opaque_pipeline`].
    pub opaque_pipeline_crossfade: wgpu::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::cutoff_pipeline`].
    pub cutoff_pipeline_crossfade: wgpu::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::blend_pipeline`].
    pub blend_pipeline_crossfade: wgpu::RenderPipeline,
    pub material_bg_layout: BindGroupLayoutHandle,
    pub instance_bg_layout: BindGroupLayoutHandle,
    pub empty_bg: wgpu::BindGroup,
}

impl Resource for StylizedPipelineRes {}

impl StylizedPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        bind_groups: &mut BindGroupStore,
        camera_bg_layout: BindGroupLayoutHandle,
        model_bg_layout: BindGroupLayoutHandle,
        instance_bg_layout: BindGroupLayoutHandle,
        target_settings: &RenderTargetSettings,
    ) -> Self {
        let material_bg_layout = StylizedMaterial::bind_group_layout(gpu, bind_groups);
        let shader_source = StylizedMaterial::shader_source();
        let shader_module = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("stylized_shader"),
                source: wgpu::ShaderSource::Wgsl(shader_source.into()),
            });

        let mut crossfade_defines = BTreeSet::new();
        crossfade_defines.insert("LOD_CROSSFADE".to_string());
        let crossfade_shader_source =
            StylizedMaterial::shader_source_with_defines(&crossfade_defines);
        let crossfade_shader_module =
            gpu.device()
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("stylized_shader_crossfade"),
                    source: wgpu::ShaderSource::Wgsl(crossfade_shader_source.into()),
                });

        let camera_layout = bind_groups.get_layout(camera_bg_layout).unwrap();
        let model_layout = bind_groups.get_layout(model_bg_layout).unwrap();
        let material_layout = bind_groups.get_layout(material_bg_layout).unwrap();
        let instance_layout = bind_groups.get_layout(instance_bg_layout).unwrap();
        let empty_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("stylized_empty"),
                    entries: &[],
                });
        let empty_bg = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stylized_empty"),
            layout: &empty_bg_layout,
            entries: &[],
        });

        let pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("stylized_pipeline"),
                    bind_group_layouts: &[
                        camera_layout,
                        &empty_bg_layout,
                        model_layout,
                        material_layout,
                        instance_layout,
                    ],
                    immediate_size: 0,
                });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: 48,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 12,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 24,
                    shader_location: 2,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 32,
                    shader_location: 3,
                },
            ],
        };

        let make_pipeline = |label: &str,
                             module: &wgpu::ShaderModule,
                             blend: Option<wgpu::BlendState>,
                             depth_write: bool|
         -> wgpu::RenderPipeline {
            gpu.device()
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module,
                        entry_point: Some("vs_main"),
                        buffers: std::slice::from_ref(&vertex_layout),
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module,
                        entry_point: Some("fs_main"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: target_settings.hdr_format,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: target_settings.depth_format,
                        depth_write_enabled: depth_write,
                        depth_compare: wgpu::CompareFunction::Less,
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    }),
                    multisample: wgpu::MultisampleState {
                        count: target_settings.sample_count,
                        ..Default::default()
                    },
                    multiview_mask: None,
                    cache: None,
                })
        };

        Self {
            opaque_pipeline: make_pipeline("stylized_opaque", &shader_module, None, true),
            cutoff_pipeline: make_pipeline("stylized_cutoff", &shader_module, None, true),
            blend_pipeline: make_pipeline(
                "stylized_blend",
                &shader_module,
                Some(wgpu::BlendState::ALPHA_BLENDING),
                false,
            ),
            opaque_pipeline_crossfade: make_pipeline(
                "stylized_opaque_crossfade",
                &crossfade_shader_module,
                None,
                true,
            ),
            cutoff_pipeline_crossfade: make_pipeline(
                "stylized_cutoff_crossfade",
                &crossfade_shader_module,
                None,
                true,
            ),
            blend_pipeline_crossfade: make_pipeline(
                "stylized_blend_crossfade",
                &crossfade_shader_module,
                Some(wgpu::BlendState::ALPHA_BLENDING),
                false,
            ),
            material_bg_layout,
            instance_bg_layout,
            empty_bg,
        }
    }

    pub fn pipeline_for(&self, alpha_mode: AlphaMode) -> &wgpu::RenderPipeline {
        self.pipeline_for_with_crossfade(alpha_mode, false)
    }

    /// Select a pipeline by `alpha_mode` with optional `LOD_CROSSFADE`. Pass
    /// `crossfade = true` to use the crossfade-enabled variant; the per-draw
    /// wiring lands in commit 2.6, so callers should pass `false` today.
    pub fn pipeline_for_with_crossfade(
        &self,
        alpha_mode: AlphaMode,
        crossfade: bool,
    ) -> &wgpu::RenderPipeline {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::PBR_TEXTURE_BASE_COLOR;

    #[test]
    fn uniforms_carry_texture_flags() {
        let material = StylizedMaterial::default();
        let uniforms = material.to_uniforms_with_texture_flags(PBR_TEXTURE_BASE_COLOR);
        assert_eq!(uniforms.texture_flags, PBR_TEXTURE_BASE_COLOR);
        assert_eq!(uniforms.double_sided, 1);
    }

    #[test]
    fn shader_preprocesses_successfully() {
        let source = StylizedMaterial::shader_source();
        assert!(source.contains("fs_main"));
        assert!(source.contains("srgb_to_linear"));
    }
}
