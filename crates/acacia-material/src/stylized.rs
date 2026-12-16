use std::any::Any;
use std::collections::BTreeSet;

use acacia_core::{Asset, Color, MaterialPipelineKind};
use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupStore, BufferStore, CachedBindGroupEntry, GpuBindGroupId, GpuBindGroupLayoutId, GpuBufferId, GpuDevice,
    GpuSamplerId, GpuTextureId, RuntimeTexture, SamplerCache, TextureStore,
};
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_render::RenderTargetSettings;
use acacia_rhi::Handle as GpuHandle;

use crate::material::{
    AlphaMode, AssetTextureSource, BaseTextureSource, Material, MaterialGpuSignature, MaterialTextureBindings,
    MaterialTextureSources, PBR_TEXTURE_BASE_COLOR, StylizedTextureSources,
};

mod pipeline;

pub use pipeline::StylizedPipelineRes;

/// Stylized toon material for anime and illustrative 3D assets.
#[derive(Debug, Clone)]
pub struct StylizedMaterial {
    pub base_color: Color,
    pub shade_color: Color,
    pub rim_color: Color,
    pub outline_color: Color,
    pub albedo_texture: Option<Handle<Texture>>,
    pub albedo_runtime_texture: Option<GpuHandle<RuntimeTexture>>,
    pub normal_texture_asset: Option<Handle<Texture>>,
    pub shade_texture_asset: Option<Handle<Texture>>,
    pub shade_mask_texture_asset: Option<Handle<Texture>>,
    pub matcap_texture_asset: Option<Handle<Texture>>,
    pub matcap_mask_texture_asset: Option<Handle<Texture>>,
    pub rim_mask_texture_asset: Option<Handle<Texture>>,
    pub outline_mask_texture_asset: Option<Handle<Texture>>,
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
                asset: self.normal_texture_asset.as_ref(),
                sampler: Default::default(),
            },
            shade: AssetTextureSource {
                asset: self.shade_texture_asset.as_ref(),
                sampler: Default::default(),
            },
            shade_mask: AssetTextureSource {
                asset: self.shade_mask_texture_asset.as_ref(),
                sampler: Default::default(),
            },
            matcap: AssetTextureSource {
                asset: self.matcap_texture_asset.as_ref(),
                sampler: Default::default(),
            },
            matcap_mask: AssetTextureSource {
                asset: self.matcap_mask_texture_asset.as_ref(),
                sampler: Default::default(),
            },
            rim_mask: AssetTextureSource {
                asset: self.rim_mask_texture_asset.as_ref(),
                sampler: Default::default(),
            },
            outline_mask: AssetTextureSource {
                asset: self.outline_mask_texture_asset.as_ref(),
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
                self.base_color.r,
                self.base_color.g,
                self.base_color.b,
                self.base_color.a,
                self.shade_color.r,
                self.shade_color.g,
                self.shade_color.b,
                self.shade_color.a,
                self.rim_color.r,
                self.rim_color.g,
                self.rim_color.b,
                self.rim_color.a,
                self.outline_color.r,
                self.outline_color.g,
                self.outline_color.b,
                self.outline_color.a,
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
        layout: GpuBindGroupLayoutId,
        texture_bindings: MaterialTextureBindings,
        _profiles: Option<&crate::DiffusionProfileTable>,
    ) -> Option<(GpuBufferId, GpuBindGroupId)> {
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
            base_color: Color::WHITE,
            shade_color: Color::new(0.72, 0.68, 0.82, 1.0),
            rim_color: Color::new(0.85, 0.78, 1.0, 1.0),
            outline_color: Color::new(0.025, 0.023, 0.032, 1.0),
            albedo_texture: None,
            albedo_runtime_texture: None,
            normal_texture_asset: None,
            shade_texture_asset: None,
            shade_mask_texture_asset: None,
            matcap_texture_asset: None,
            matcap_mask_texture_asset: None,
            rim_mask_texture_asset: None,
            outline_mask_texture_asset: None,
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
        let texture_flags = if self.albedo_texture.is_some() || self.albedo_runtime_texture.is_some() {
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
            base_color: [
                self.base_color.r,
                self.base_color.g,
                self.base_color.b,
                self.base_color.a,
            ],
            shade_color: [
                self.shade_color.r,
                self.shade_color.g,
                self.shade_color.b,
                self.shade_color.a,
            ],
            rim_color: [self.rim_color.r, self.rim_color.g, self.rim_color.b, self.rim_color.a],
            outline_color: [
                self.outline_color.r,
                self.outline_color.g,
                self.outline_color.b,
                self.outline_color.a,
            ],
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
            base_color: Color::new(base_color[0], base_color[1], base_color[2], base_color[3]),
            ..Default::default()
        };
        material.to_uniforms_with_texture_flags(0)
    }

    pub fn bind_group_layout(gpu: &GpuDevice, bind_groups: &mut BindGroupStore) -> GpuBindGroupLayoutId {
        let mut entries = vec![crate::binding_layouts::fragment_uniform_entry(0)];
        entries.extend((0..8).flat_map(|slot| {
            let base = slot * 2 + 1;
            [
                crate::binding_layouts::fragment_texture_entry(base),
                crate::binding_layouts::fragment_sampler_entry(base + 1),
            ]
        }));
        bind_groups.create_layout(
            gpu,
            &acacia_rhi::BindGroupLayoutDescriptor::new(entries).with_label("stylized_material"),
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
        layout: GpuBindGroupLayoutId,
        texture_handle: GpuTextureId,
        sampler_handle: GpuSamplerId,
    ) -> (GpuBufferId, GpuBindGroupId) {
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
        layout: GpuBindGroupLayoutId,
        uniforms: &StylizedMaterialUniforms,
        albedo_texture: GpuTextureId,
        sampler_handle: GpuSamplerId,
        normal_texture: Option<GpuTextureId>,
        matcap_texture: Option<GpuTextureId>,
        shade_texture: Option<GpuTextureId>,
        shade_mask_texture: Option<GpuTextureId>,
        matcap_mask_texture: Option<GpuTextureId>,
        rim_mask_texture: Option<GpuTextureId>,
        outline_mask_texture: Option<GpuTextureId>,
    ) -> (GpuBufferId, GpuBindGroupId) {
        let data = bytemuck::bytes_of(uniforms);
        let buffer = buffers.create_init(gpu, "stylized_material", data, acacia_rhi::BufferUsages::UNIFORM);
        let slot_textures = [
            albedo_texture,
            normal_texture.unwrap_or(albedo_texture),
            matcap_texture.unwrap_or(albedo_texture),
            shade_texture.unwrap_or(albedo_texture),
            shade_mask_texture.unwrap_or(albedo_texture),
            matcap_mask_texture.unwrap_or(albedo_texture),
            rim_mask_texture.unwrap_or(albedo_texture),
            outline_mask_texture.unwrap_or(albedo_texture),
        ];
        let mut entries = vec![CachedBindGroupEntry::Buffer {
            binding: 0,
            handle: buffer,
        }];
        for (slot, handle) in slot_textures.into_iter().enumerate() {
            let base = slot as u32 * 2 + 1;
            entries.push(CachedBindGroupEntry::TextureView { binding: base, handle });
            entries.push(CachedBindGroupEntry::Sampler {
                binding: base + 1,
                handle: sampler_handle,
            });
        }
        let bind_group = bind_groups
            .create_group(gpu, layout, &entries, buffers, textures, samplers)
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

#[cfg(test)]
#[path = "tests/stylized/mod.rs"]
mod tests;
