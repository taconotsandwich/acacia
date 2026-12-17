use std::any::Any;
use std::collections::BTreeSet;

use acacia_core::{Asset, Color, MaterialPipelineKind};
use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuBindGroupId, GpuBindGroupLayoutId, GpuBufferId, GpuDevice, GpuSamplerId,
    GpuTextureId, RuntimeTexture, SamplerCache, TextureStore,
};
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_render::RenderTargetSettings;
use acacia_rhi::Handle as GpuHandle;

use acacia_render::material::TextureSampler;

use crate::material::{
    AlphaMode, BaseTextureSource, Material, MaterialGpuSignature, MaterialTextureBindings, MaterialTextureSources,
    UnlitTextureSources,
};

mod pipeline;

pub use pipeline::UnlitPipelineRes;

/// Flat-color or textured material with no lighting response.
#[derive(Debug, Clone)]
pub struct UnlitMaterial {
    pub base_color: Color,
    pub albedo_texture: Option<Handle<Texture>>,
    pub albedo_runtime_texture: Option<GpuHandle<RuntimeTexture>>,
    pub alpha_mode: AlphaMode,
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
    /// UV rotation in radians about the UV-space origin (0,0). Matches glTF
    /// `KHR_texture_transform` rotation; composed in KHR order (scale, then
    /// rotate, then translate) with `tiling`/`offset`. Default 0.0 is identity.
    pub uv_rotation: f32,
    pub double_sided: bool,
    /// Authored GPU sampler for the base-color texture.
    pub base_color_sampler: TextureSampler,
}

impl acacia_core::Resource for UnlitMaterial {}
impl Asset for UnlitMaterial {
    const TYPE_NAME: &'static str = "acacia.material.unlitmaterial";
}

impl Material for UnlitMaterial {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn pipeline_kind(&self) -> MaterialPipelineKind {
        MaterialPipelineKind::Unlit
    }
    fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }
    fn double_sided(&self) -> bool {
        self.double_sided
    }
    fn set_base_runtime_texture(&mut self, texture: Option<GpuHandle<RuntimeTexture>>) {
        self.albedo_runtime_texture = texture;
    }
    fn texture_sources(&self) -> MaterialTextureSources<'_> {
        MaterialTextureSources::Unlit(UnlitTextureSources {
            base: BaseTextureSource {
                asset: self.albedo_texture.as_ref(),
                runtime: self.albedo_runtime_texture,
                sampler: self.base_color_sampler,
            },
        })
    }
    fn gpu_signature_for_textures(
        &self,
        texture_bindings: &MaterialTextureBindings,
        _profiles: Option<&crate::DiffusionProfileTable>,
    ) -> MaterialGpuSignature {
        MaterialGpuSignature::new(
            MaterialPipelineKind::Unlit,
            self.alpha_mode,
            texture_bindings,
            &[
                self.base_color.r,
                self.base_color.g,
                self.base_color.b,
                self.base_color.a,
                self.tiling[0],
                self.tiling[1],
                self.offset[0],
                self.offset[1],
                self.uv_rotation,
            ],
        )
    }
    fn create_gpu_bind_group(
        &self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: GpuBindGroupLayoutId,
        texture: GpuTextureId,
        sampler: GpuSamplerId,
        texture_ready: bool,
    ) -> Option<(GpuBufferId, GpuBindGroupId)> {
        let mut uniforms = self.to_uniforms();
        uniforms.has_texture = u32::from(texture_ready);
        Some(Self::create_bind_group_raw(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            &uniforms,
            texture,
            sampler,
        ))
    }
}

impl Default for UnlitMaterial {
    fn default() -> Self {
        Self {
            base_color: Color::WHITE,
            albedo_texture: None,
            albedo_runtime_texture: None,
            alpha_mode: AlphaMode::Opaque,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            uv_rotation: 0.0,
            double_sided: false,
            base_color_sampler: TextureSampler::default(),
        }
    }
}

/// GPU-side uniform data for an unlit material.
/// Must match the `MaterialUniforms` struct in `unlit.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UnlitMaterialUniforms {
    pub base_color: [f32; 4],
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
    pub alpha_cutoff: f32,
    pub has_texture: u32,
    /// UV rotation in radians (glTF `KHR_texture_transform` convention). Occupies
    /// the first former `_padding` slot, so a default 0.0 keeps the bytes
    /// identical and the struct stays 48 bytes.
    pub uv_rotation: f32,
    pub _padding: f32,
}

impl UnlitMaterial {
    /// Build the GPU uniforms from this material's CPU-side data.
    #[doc(hidden)]
    pub fn to_uniforms(&self) -> UnlitMaterialUniforms {
        let alpha_cutoff = match self.alpha_mode {
            AlphaMode::Cutoff(c) => c,
            _ => 0.0,
        };
        UnlitMaterialUniforms {
            base_color: [
                self.base_color.r,
                self.base_color.g,
                self.base_color.b,
                self.base_color.a,
            ],
            tiling: self.tiling,
            offset: self.offset,
            alpha_cutoff,
            has_texture: if self.albedo_texture.is_some() || self.albedo_runtime_texture.is_some() {
                1
            } else {
                0
            },
            uv_rotation: self.uv_rotation,
            _padding: 0.0,
        }
    }

    /// Build uniforms from raw parameters (used by engine when no full material is available).
    #[cfg(test)]
    pub(crate) fn uniforms_from_color(base_color: [f32; 4]) -> UnlitMaterialUniforms {
        UnlitMaterialUniforms {
            base_color,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_cutoff: 0.0,
            has_texture: 0,
            uv_rotation: 0.0,
            _padding: 0.0,
        }
    }

    /// Create the bind group layout for unlit material (group 3):
    /// binding 0 = uniform buffer, binding 1 = texture, binding 2 = sampler.
    #[doc(hidden)]
    pub fn bind_group_layout(gpu: &GpuDevice, bind_groups: &mut BindGroupStore) -> GpuBindGroupLayoutId {
        crate::binding_layouts::single_texture_material_layout(gpu, bind_groups, "unlit_material")
    }

    /// Create a bind group for this material's uniforms, texture, and sampler.
    ///
    /// `texture_handle` is the albedo texture or a white fallback.
    /// `sampler_handle` is the sampler to use for the texture.
    #[allow(clippy::too_many_arguments)]
    #[doc(hidden)]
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
        Self::create_bind_group_raw(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            &uniforms,
            texture_handle,
            sampler_handle,
        )
    }

    /// Create a bind group from raw uniforms (no full UnlitMaterial needed).
    #[allow(clippy::too_many_arguments)]
    #[doc(hidden)]
    pub fn create_bind_group_raw(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: GpuBindGroupLayoutId,
        uniforms: &UnlitMaterialUniforms,
        texture_handle: GpuTextureId,
        sampler_handle: GpuSamplerId,
    ) -> (GpuBufferId, GpuBindGroupId) {
        crate::binding_layouts::create_single_texture_material_bind_group(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            "unlit_material",
            layout,
            bytemuck::bytes_of(uniforms),
            texture_handle,
            sampler_handle,
        )
    }

    #[cfg(feature = "shader-authoring")]
    pub fn shader_source() -> String {
        Self::shader_source_with_defines(&BTreeSet::new())
    }

    #[cfg(feature = "shader-authoring")]
    pub fn shader_source_with_defines(defines: &BTreeSet<String>) -> String {
        crate::shader_registry::compose(&crate::shader_registry::UNLIT_FORWARD, defines)
    }
}

/// Create a 1x1 white RGBA8 texture for use as a fallback when no albedo texture is set.
pub fn create_white_fallback_texture(gpu: &GpuDevice, textures: &mut TextureStore) -> GpuTextureId {
    let desc = acacia_rhi::TextureDescriptor::new(
        acacia_rhi::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        acacia_rhi::TextureDimension::D2,
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
    )
    .with_label("white_fallback");
    let handle = textures.create(gpu, &desc);
    textures
        .write(
            gpu,
            handle,
            &[255u8, 255, 255, 255],
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: None,
            },
            acacia_rhi::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        )
        .expect("failed to write white fallback texture");
    handle
}

#[cfg(test)]
#[path = "tests/unlit/mod.rs"]
mod tests;
