use std::any::Any;
use std::collections::BTreeSet;

use acacia_core::Asset;
use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferHandle,
    BufferStore, GpuDevice, Handle as GpuHandle, RuntimeTexture, SamplerCache, SamplerHandle,
    TextureHandle, TextureStore,
};
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_mesh::SurfaceVertex;
use acacia_render::RenderTargetSettings;

use crate::material::{
    AlphaMode, AssetTextureSource, BaseTextureSource, Material, MaterialGpuSignature,
    MaterialPipelineKind, MaterialTextureBindings, MaterialTextureSources, PBR_TEXTURE_BASE_COLOR,
    StylizedTextureSources,
};

mod pipeline;

pub use pipeline::StylizedPipelineRes;

/// Stylized toon material for anime and illustrative 3D assets.
#[derive(Debug, Clone)]
pub struct StylizedMaterial {
    pub base_color: [f32; 4],
    pub shade_color: [f32; 4],
    pub rim_color: [f32; 4],
    pub outline_color: [f32; 4],
    pub albedo_texture: Option<Handle<Texture>>,
    pub albedo_runtime_texture: Option<GpuHandle<RuntimeTexture>>,
    pub normal_texture: Option<Handle<Texture>>,
    pub shade_texture: Option<Handle<Texture>>,
    pub shade_mask_texture: Option<Handle<Texture>>,
    pub matcap_texture: Option<Handle<Texture>>,
    pub matcap_mask_texture: Option<Handle<Texture>>,
    pub rim_mask_texture: Option<Handle<Texture>>,
    pub outline_mask_texture: Option<Handle<Texture>>,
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
impl Asset for StylizedMaterial {
    const TYPE_NAME: &'static str = "acacia.material.stylizedmaterial";
}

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

    fn set_base_runtime_texture(&mut self, texture: Option<GpuHandle<RuntimeTexture>>) {
        self.albedo_runtime_texture = texture;
    }

    fn texture_sources(&self) -> MaterialTextureSources<'_> {
        MaterialTextureSources::Stylized(StylizedTextureSources {
            base: BaseTextureSource {
                asset: self.albedo_texture.as_ref(),
                runtime: self.albedo_runtime_texture,
                sampler: Default::default(),
            },
            normal: AssetTextureSource {
                asset: self.normal_texture.as_ref(),
                sampler: Default::default(),
            },
            shade: AssetTextureSource {
                asset: self.shade_texture.as_ref(),
                sampler: Default::default(),
            },
            shade_mask: AssetTextureSource {
                asset: self.shade_mask_texture.as_ref(),
                sampler: Default::default(),
            },
            matcap: AssetTextureSource {
                asset: self.matcap_texture.as_ref(),
                sampler: Default::default(),
            },
            matcap_mask: AssetTextureSource {
                asset: self.matcap_mask_texture.as_ref(),
                sampler: Default::default(),
            },
            rim_mask: AssetTextureSource {
                asset: self.rim_mask_texture.as_ref(),
                sampler: Default::default(),
            },
            outline_mask: AssetTextureSource {
                asset: self.outline_mask_texture.as_ref(),
                sampler: Default::default(),
            },
        })
    }

    fn gpu_signature_for_textures(
        &self,
        texture_bindings: &MaterialTextureBindings,
        _profiles: Option<&crate::DiffusionProfileTable>,
    ) -> MaterialGpuSignature {
        MaterialGpuSignature::new(
            MaterialPipelineKind::Stylized,
            self.alpha_mode,
            texture_bindings,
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
        _profiles: Option<&crate::DiffusionProfileTable>,
    ) -> Option<(BufferHandle, BindGroupHandle)> {
        let MaterialTextureBindings::Stylized(texture_bindings) = texture_bindings else {
            panic!("stylized material received non-stylized texture bindings");
        };
        let uniforms = self.to_uniforms_with_texture_flags(texture_bindings.ready_mask());
        Some(Self::create_bind_group_raw_full(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            &uniforms,
            texture_bindings.base.texture,
            texture_bindings.base.sampler,
            Some(texture_bindings.normal.texture),
            Some(texture_bindings.matcap.texture),
            Some(texture_bindings.shade.texture),
            Some(texture_bindings.shade_mask.texture),
            Some(texture_bindings.matcap_mask.texture),
            Some(texture_bindings.rim_mask.texture),
            Some(texture_bindings.outline_mask.texture),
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
            rim_mask_texture: None,
            outline_mask_texture: None,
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
            &acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("stylized_material"),
                entries: &[
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Uniform,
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
                    texture_entry(13),
                    sampler_entry(14),
                    texture_entry(15),
                    sampler_entry(16),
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
        rim_mask_texture: Option<TextureHandle>,
        outline_mask_texture: Option<TextureHandle>,
    ) -> (BufferHandle, BindGroupHandle) {
        let data = bytemuck::bytes_of(uniforms);
        let buffer = buffers.create_init(
            gpu,
            "stylized_material",
            data,
            acacia_gpu::api::BufferUsages::UNIFORM,
        );
        let normal_tex = normal_texture.unwrap_or(albedo_texture);
        let matcap_tex = matcap_texture.unwrap_or(albedo_texture);
        let shade_tex = shade_texture.unwrap_or(albedo_texture);
        let shade_mask_tex = shade_mask_texture.unwrap_or(albedo_texture);
        let matcap_mask_tex = matcap_mask_texture.unwrap_or(albedo_texture);
        let rim_mask_tex = rim_mask_texture.unwrap_or(albedo_texture);
        let outline_mask_tex = outline_mask_texture.unwrap_or(albedo_texture);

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
                    BindGroupEntry::TextureView {
                        binding: 13,
                        handle: rim_mask_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 14,
                        handle: sampler_handle,
                    },
                    BindGroupEntry::TextureView {
                        binding: 15,
                        handle: outline_mask_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 16,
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

    #[cfg(feature = "shader-authoring")]
    pub fn shader_source() -> String {
        Self::shader_source_with_defines(&BTreeSet::new())
    }

    #[cfg(feature = "shader-authoring")]
    pub fn shader_source_with_defines(defines: &BTreeSet<String>) -> String {
        crate::shader_registry::compose(&crate::shader_registry::STYLIZED_FORWARD, defines)
    }
}

fn texture_entry(binding: u32) -> acacia_gpu::api::BindGroupLayoutEntry {
    acacia_gpu::api::BindGroupLayoutEntry {
        binding,
        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
        ty: acacia_gpu::api::BindingType::Texture {
            sample_type: acacia_gpu::api::TextureSampleType::Float { filterable: true },
            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> acacia_gpu::api::BindGroupLayoutEntry {
    acacia_gpu::api::BindGroupLayoutEntry {
        binding,
        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
        ty: acacia_gpu::api::BindingType::Sampler(acacia_gpu::api::SamplerBindingType::Filtering),
        count: None,
    }
}

#[cfg(test)]
#[path = "tests/stylized/mod.rs"]
mod tests;
