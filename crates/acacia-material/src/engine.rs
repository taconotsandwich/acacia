//! Engine-facing sealed material trait, GPU bind-group/uniform helpers, and
//! validation entry points for built-in material assets and diffusion profiles.

pub mod builtin_fields;

use std::any::Any;

use acacia_core::MaterialPipelineKind;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuBindGroupId, GpuBindGroupLayoutId, GpuBufferId, GpuDevice, GpuSamplerId,
    GpuTextureId, RuntimeTexture, SamplerCache, TextureStore,
};
use acacia_rhi::Handle as GpuHandle;
use glam::Vec3;

use crate::diffusion_profile::{DiffusionProfile, InvalidDiffusionProfile};
use crate::lit::{LitMaterial, LitMaterialUniforms};
use crate::material::{
    AlphaMode, LitTextureSources, MaterialGpuSignature, MaterialPassInfo, MaterialTextureBindings,
    MaterialTextureSources, PBR_TEXTURE_SLOT_COUNT, PbrTextureSources, StylizedTextureSources, UnlitTextureSources,
};
use crate::pbr::{PbrMaterial, PbrMaterialUniforms, ShadingModel};
use crate::stylized::{StylizedMaterial, StylizedMaterialUniforms};
use crate::unlit::{UnlitMaterial, UnlitMaterialUniforms};

/// Sealed engine supertrait of [`crate::Material`], carrying type-erased
/// downcasting, pass routing, GPU signatures, texture sources, and bind-group
/// construction.
pub trait MaterialEngine: Send + Sync + 'static {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn pipeline_kind(&self) -> MaterialPipelineKind;

    /// Drive the material's base-color from a live runtime texture.
    fn set_base_runtime_texture(&mut self, _texture: Option<GpuHandle<RuntimeTexture>>) {}

    fn texture_sources(&self) -> MaterialTextureSources<'_> {
        match self.pipeline_kind() {
            MaterialPipelineKind::Unlit => MaterialTextureSources::Unlit(UnlitTextureSources::default()),
            MaterialPipelineKind::Lit => MaterialTextureSources::Lit(LitTextureSources::default()),
            MaterialPipelineKind::Pbr => MaterialTextureSources::Pbr(PbrTextureSources::default()),
            MaterialPipelineKind::Stylized => MaterialTextureSources::Stylized(StylizedTextureSources::default()),
        }
    }

    fn pass_info(&self) -> MaterialPassInfo {
        MaterialPassInfo::for_builtin(self.pipeline_kind(), AlphaMode::Opaque)
    }

    fn gpu_signature_for_textures(
        &self,
        texture_bindings: &MaterialTextureBindings,
        _profiles: Option<&crate::DiffusionProfileTable>,
    ) -> MaterialGpuSignature {
        MaterialGpuSignature::new(self.pipeline_kind(), self.pass_info().alpha_mode, texture_bindings, &[])
    }

    #[allow(clippy::too_many_arguments)]
    fn create_gpu_bind_group(
        &self,
        _gpu: &GpuDevice,
        _buffers: &mut BufferStore,
        _bind_groups: &mut BindGroupStore,
        _textures: &TextureStore,
        _samplers: &SamplerCache,
        _layout: GpuBindGroupLayoutId,
        _texture: GpuTextureId,
        _sampler: GpuSamplerId,
        _texture_ready: bool,
    ) -> Option<(GpuBufferId, GpuBindGroupId)> {
        None
    }

    #[allow(clippy::too_many_arguments)]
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
        let base = texture_bindings.base();
        self.create_gpu_bind_group(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            base.texture,
            base.sampler,
            base.ready,
        )
    }
}

/// Convert a wire integer into a [`ShadingModel`].
pub const fn shading_model_from_u32(value: u32) -> Option<ShadingModel> {
    match value {
        0 => Some(ShadingModel::Standard),
        1 => Some(ShadingModel::Hair),
        2 => Some(ShadingModel::Eye),
        _ => None,
    }
}

/// Validate a [`DiffusionProfile`].
pub fn validate_diffusion_profile(profile: &DiffusionProfile) -> Result<(), InvalidDiffusionProfile> {
    profile.validate()
}

/// Return per-channel Burley scattering distances of `profile`, in metres.
pub fn diffusion_profile_channel_distances(profile: &DiffusionProfile) -> Vec3 {
    profile.channel_distances()
}

pub fn unlit_base_runtime_texture(material: &UnlitMaterial) -> Option<GpuHandle<RuntimeTexture>> {
    material.albedo_runtime_texture
}

pub fn set_unlit_base_runtime_texture(material: &mut UnlitMaterial, texture: Option<GpuHandle<RuntimeTexture>>) {
    material.albedo_runtime_texture = texture;
}

pub fn unlit_to_uniforms(material: &UnlitMaterial) -> UnlitMaterialUniforms {
    material.to_uniforms()
}

pub fn unlit_bind_group_layout(gpu: &GpuDevice, bind_groups: &mut BindGroupStore) -> GpuBindGroupLayoutId {
    UnlitMaterial::bind_group_layout(gpu, bind_groups)
}

#[allow(clippy::too_many_arguments)]
pub fn unlit_create_bind_group(
    material: &UnlitMaterial,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    textures: &TextureStore,
    samplers: &SamplerCache,
    layout: GpuBindGroupLayoutId,
    texture_handle: GpuTextureId,
    sampler_handle: GpuSamplerId,
) -> (GpuBufferId, GpuBindGroupId) {
    material.create_bind_group(
        gpu,
        buffers,
        bind_groups,
        textures,
        samplers,
        layout,
        texture_handle,
        sampler_handle,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn unlit_create_bind_group_raw(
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
    UnlitMaterial::create_bind_group_raw(
        gpu,
        buffers,
        bind_groups,
        textures,
        samplers,
        layout,
        uniforms,
        texture_handle,
        sampler_handle,
    )
}

pub fn lit_base_runtime_texture(material: &LitMaterial) -> Option<GpuHandle<RuntimeTexture>> {
    material.albedo_runtime_texture
}

pub fn set_lit_base_runtime_texture(material: &mut LitMaterial, texture: Option<GpuHandle<RuntimeTexture>>) {
    material.albedo_runtime_texture = texture;
}

pub fn lit_to_uniforms(material: &LitMaterial) -> LitMaterialUniforms {
    material.to_uniforms()
}

pub fn lit_bind_group_layout(gpu: &GpuDevice, bind_groups: &mut BindGroupStore) -> GpuBindGroupLayoutId {
    LitMaterial::bind_group_layout(gpu, bind_groups)
}

#[allow(clippy::too_many_arguments)]
pub fn lit_create_bind_group(
    material: &LitMaterial,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    textures: &TextureStore,
    samplers: &SamplerCache,
    layout: GpuBindGroupLayoutId,
    texture_handle: GpuTextureId,
    sampler_handle: GpuSamplerId,
) -> (GpuBufferId, GpuBindGroupId) {
    material.create_bind_group(
        gpu,
        buffers,
        bind_groups,
        textures,
        samplers,
        layout,
        texture_handle,
        sampler_handle,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn lit_create_bind_group_raw(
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
    LitMaterial::create_bind_group_raw(
        gpu,
        buffers,
        bind_groups,
        textures,
        samplers,
        layout,
        uniforms,
        texture_handle,
        sampler_handle,
    )
}

pub fn pbr_base_runtime_texture(material: &PbrMaterial) -> Option<GpuHandle<RuntimeTexture>> {
    material.albedo_runtime_texture
}

pub fn set_pbr_base_runtime_texture(material: &mut PbrMaterial, texture: Option<GpuHandle<RuntimeTexture>>) {
    material.albedo_runtime_texture = texture;
}

pub fn pbr_validate_subsurface(material: &PbrMaterial) -> Result<(), &'static str> {
    material.validate_subsurface()
}

pub fn pbr_to_uniforms(material: &PbrMaterial) -> PbrMaterialUniforms {
    material.to_uniforms()
}

pub fn pbr_to_uniforms_with_texture_flags(material: &PbrMaterial, texture_flags: u32) -> PbrMaterialUniforms {
    material.to_uniforms_with_texture_flags(texture_flags)
}

pub fn pbr_bind_group_layout(gpu: &GpuDevice, bind_groups: &mut BindGroupStore) -> GpuBindGroupLayoutId {
    PbrMaterial::bind_group_layout(gpu, bind_groups)
}

#[allow(clippy::too_many_arguments)]
pub fn pbr_create_bind_group(
    material: &PbrMaterial,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    textures: &TextureStore,
    samplers: &SamplerCache,
    layout: GpuBindGroupLayoutId,
    texture_handle: GpuTextureId,
    sampler_handle: GpuSamplerId,
) -> (GpuBufferId, GpuBindGroupId) {
    material.create_bind_group(
        gpu,
        buffers,
        bind_groups,
        textures,
        samplers,
        layout,
        texture_handle,
        sampler_handle,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn pbr_create_bind_group_raw(
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    textures: &TextureStore,
    samplers: &SamplerCache,
    layout: GpuBindGroupLayoutId,
    uniforms: &PbrMaterialUniforms,
    texture_handle: GpuTextureId,
    sampler_handle: GpuSamplerId,
) -> (GpuBufferId, GpuBindGroupId) {
    PbrMaterial::create_bind_group_raw(
        gpu,
        buffers,
        bind_groups,
        textures,
        samplers,
        layout,
        uniforms,
        texture_handle,
        sampler_handle,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn pbr_create_bind_group_raw_full(
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    textures: &TextureStore,
    samplers: &SamplerCache,
    layout: GpuBindGroupLayoutId,
    uniforms: &PbrMaterialUniforms,
    albedo_texture: GpuTextureId,
    samplers_per_slot: [GpuSamplerId; PBR_TEXTURE_SLOT_COUNT],
    normal_texture: Option<GpuTextureId>,
    emissive_texture: Option<GpuTextureId>,
    mr_texture: Option<GpuTextureId>,
    clearcoat_texture: Option<GpuTextureId>,
    clearcoat_normal_texture: Option<GpuTextureId>,
    sheen_color_texture: Option<GpuTextureId>,
    specular_texture: Option<GpuTextureId>,
    transmission_texture: Option<GpuTextureId>,
    anisotropy_texture: Option<GpuTextureId>,
) -> (GpuBufferId, GpuBindGroupId) {
    PbrMaterial::create_bind_group_raw_full(
        gpu,
        buffers,
        bind_groups,
        textures,
        samplers,
        layout,
        uniforms,
        albedo_texture,
        samplers_per_slot,
        normal_texture,
        emissive_texture,
        mr_texture,
        clearcoat_texture,
        clearcoat_normal_texture,
        sheen_color_texture,
        specular_texture,
        transmission_texture,
        anisotropy_texture,
    )
}

pub fn stylized_base_runtime_texture(material: &StylizedMaterial) -> Option<GpuHandle<RuntimeTexture>> {
    material.albedo_runtime_texture
}

pub fn set_stylized_base_runtime_texture(material: &mut StylizedMaterial, texture: Option<GpuHandle<RuntimeTexture>>) {
    material.albedo_runtime_texture = texture;
}

pub fn stylized_to_uniforms(material: &StylizedMaterial) -> StylizedMaterialUniforms {
    material.to_uniforms()
}

pub fn stylized_to_uniforms_with_texture_flags(
    material: &StylizedMaterial,
    texture_flags: u32,
) -> StylizedMaterialUniforms {
    material.to_uniforms_with_texture_flags(texture_flags)
}

pub fn stylized_bind_group_layout(gpu: &GpuDevice, bind_groups: &mut BindGroupStore) -> GpuBindGroupLayoutId {
    StylizedMaterial::bind_group_layout(gpu, bind_groups)
}

#[allow(clippy::too_many_arguments)]
pub fn stylized_create_bind_group(
    material: &StylizedMaterial,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    textures: &TextureStore,
    samplers: &SamplerCache,
    layout: GpuBindGroupLayoutId,
    texture_handle: GpuTextureId,
    sampler_handle: GpuSamplerId,
) -> (GpuBufferId, GpuBindGroupId) {
    material.create_bind_group(
        gpu,
        buffers,
        bind_groups,
        textures,
        samplers,
        layout,
        texture_handle,
        sampler_handle,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn stylized_create_bind_group_raw_full(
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
    StylizedMaterial::create_bind_group_raw_full(
        gpu,
        buffers,
        bind_groups,
        textures,
        samplers,
        layout,
        uniforms,
        albedo_texture,
        sampler_handle,
        normal_texture,
        matcap_texture,
        shade_texture,
        shade_mask_texture,
        matcap_mask_texture,
        rim_mask_texture,
        outline_mask_texture,
    )
}
