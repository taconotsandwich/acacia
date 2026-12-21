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

use crate::engine::MaterialEngine;
use crate::material::{
    AlphaMode, BaseTextureSource, ForwardPipelineLayouts, LitTextureSources, Material, MaterialGpuSignature,
    MaterialPassInfo, MaterialTextureBindings, MaterialTextureSources,
};

mod pipeline;

pub use pipeline::LitPipelineRes;

/// Blinn-Phong material with diffuse and specular response to lights.
#[derive(Debug, Clone)]
pub struct LitMaterial {
    pub(crate) base_color: Color,
    pub(crate) albedo_texture: Option<Handle<Texture>>,
    pub(crate) albedo_runtime_texture: Option<GpuHandle<RuntimeTexture>>,
    pub(crate) shininess: f32,
    pub(crate) alpha_mode: AlphaMode,
    pub(crate) tiling: [f32; 2],
    pub(crate) offset: [f32; 2],
}

#[cfg(test)]
#[path = "tests/lit/mod.rs"]
mod tests;
impl acacia_core::Resource for LitMaterial {}
impl Asset for LitMaterial {
    const TYPE_NAME: &'static str = "acacia.material.litmaterial";
}

impl MaterialEngine for LitMaterial {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn pipeline_kind(&self) -> MaterialPipelineKind {
        MaterialPipelineKind::Lit
    }
    fn pass_info(&self) -> MaterialPassInfo {
        MaterialPassInfo::for_builtin(MaterialPipelineKind::Lit, self.alpha_mode)
    }
    fn texture_sources(&self) -> MaterialTextureSources<'_> {
        MaterialTextureSources::Lit(LitTextureSources {
            base: BaseTextureSource {
                asset: self.albedo_texture.as_ref(),
                runtime: self.albedo_runtime_texture,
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
            MaterialPipelineKind::Lit,
            self.alpha_mode,
            texture_bindings,
            &[
                self.base_color.r,
                self.base_color.g,
                self.base_color.b,
                self.base_color.a,
                self.shininess,
                self.tiling[0],
                self.tiling[1],
                self.offset[0],
                self.offset[1],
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

impl Material for LitMaterial {
    fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }
}

impl Default for LitMaterial {
    fn default() -> Self {
        Self {
            base_color: Color::WHITE,
            albedo_texture: None,
            albedo_runtime_texture: None,
            shininess: 32.0,
            alpha_mode: AlphaMode::Opaque,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
        }
    }
}

/// GPU-side uniform data for a lit material.
/// Must match the `LitMaterialUniforms` struct in `lit/forward.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LitMaterialUniforms {
    pub base_color: [f32; 4],
    pub shininess: f32,
    pub alpha_cutoff: f32,
    pub has_texture: u32,
    pub _padding: f32,
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
}

impl LitMaterial {
    pub fn base_color(&self) -> Color {
        self.base_color
    }

    pub fn set_base_color(&mut self, base_color: Color) {
        self.base_color = base_color;
    }

    #[must_use]
    pub fn with_base_color(mut self, base_color: Color) -> Self {
        self.base_color = base_color;
        self
    }

    pub fn albedo_texture(&self) -> Option<&Handle<Texture>> {
        self.albedo_texture.as_ref()
    }

    pub fn set_albedo_texture(&mut self, albedo_texture: Option<Handle<Texture>>) {
        self.albedo_texture = albedo_texture;
    }

    #[must_use]
    pub fn with_albedo_texture(mut self, albedo_texture: Option<Handle<Texture>>) -> Self {
        self.albedo_texture = albedo_texture;
        self
    }

    pub fn shininess(&self) -> f32 {
        self.shininess
    }

    pub fn set_shininess(&mut self, shininess: f32) {
        self.shininess = shininess;
    }

    #[must_use]
    pub fn with_shininess(mut self, shininess: f32) -> Self {
        self.shininess = shininess;
        self
    }

    pub fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }

    pub fn set_alpha_mode(&mut self, alpha_mode: AlphaMode) {
        self.alpha_mode = alpha_mode;
    }

    #[must_use]
    pub fn with_alpha_mode(mut self, alpha_mode: AlphaMode) -> Self {
        self.alpha_mode = alpha_mode;
        self
    }

    pub fn tiling(&self) -> [f32; 2] {
        self.tiling
    }

    pub fn set_tiling(&mut self, tiling: [f32; 2]) {
        self.tiling = tiling;
    }

    #[must_use]
    pub fn with_tiling(mut self, tiling: [f32; 2]) -> Self {
        self.tiling = tiling;
        self
    }

    pub fn offset(&self) -> [f32; 2] {
        self.offset
    }

    pub fn set_offset(&mut self, offset: [f32; 2]) {
        self.offset = offset;
    }

    #[must_use]
    pub fn with_offset(mut self, offset: [f32; 2]) -> Self {
        self.offset = offset;
        self
    }

    /// Build the GPU uniforms from this material's CPU-side data.
    pub(crate) fn to_uniforms(&self) -> LitMaterialUniforms {
        let alpha_cutoff = match self.alpha_mode {
            AlphaMode::Cutoff(c) => c,
            _ => 0.0,
        };
        LitMaterialUniforms {
            base_color: [
                self.base_color.r,
                self.base_color.g,
                self.base_color.b,
                self.base_color.a,
            ],
            shininess: self.shininess,
            alpha_cutoff,
            has_texture: if self.albedo_texture.is_some() || self.albedo_runtime_texture.is_some() {
                1
            } else {
                0
            },
            _padding: 0.0,
            tiling: self.tiling,
            offset: self.offset,
        }
    }

    /// Build uniforms from raw parameters (used by engine when no full material is available).
    #[cfg(test)]
    pub(crate) fn uniforms_from_params(base_color: [f32; 4], shininess: f32, alpha_cutoff: f32) -> LitMaterialUniforms {
        LitMaterialUniforms {
            base_color,
            shininess,
            alpha_cutoff,
            has_texture: 0,
            _padding: 0.0,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
        }
    }

    /// Create the bind group layout for lit material (group 3):
    /// binding 0 = uniform buffer, binding 1 = texture, binding 2 = sampler.
    pub(crate) fn bind_group_layout(gpu: &GpuDevice, bind_groups: &mut BindGroupStore) -> GpuBindGroupLayoutId {
        crate::binding_layouts::single_texture_material_layout(gpu, bind_groups, "lit_material")
    }

    /// Create a bind group for this material's uniforms, texture, and sampler.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_bind_group(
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

    /// Create a bind group from raw uniforms (no full LitMaterial needed).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_bind_group_raw(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: GpuBindGroupLayoutId,
        uniforms: &LitMaterialUniforms,
        texture_handle: GpuTextureId,
        sampler_handle: GpuSamplerId,
    ) -> (GpuBufferId, GpuBindGroupId) {
        crate::binding_layouts::create_single_texture_material_bind_group(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            "lit_material",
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
        crate::shader_registry::compose(&crate::shader_registry::LIT_FORWARD, defines)
    }
}
