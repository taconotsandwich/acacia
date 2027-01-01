//! Engine-facing sealed material trait, GPU bind-group/uniform helpers, and
//! validation entry points for built-in material assets and diffusion profiles.

use acacia_core::engine::{ToGlam, ToScript};
pub mod builtin_fields;

use std::any::Any;

use acacia_core::{AlphaMode, MaterialPipelineKind};
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuBindGroupId, GpuBindGroupLayoutId, GpuBufferId, GpuDevice, GpuSamplerId,
    GpuTextureId, SamplerCache, TextureStore,
};
use glam::{Vec2, Vec3};

use crate::diffusion_profile::{DiffusionProfile, InvalidDiffusionProfile};
use crate::lit::{LitMaterial, LitMaterialUniforms};
use crate::material::{
    LitTextureSources, MaterialGpuSignature, MaterialPassInfo, MaterialTextureBindings, MaterialTextureSources,
    MaterialUniforms, PBR_TEXTURE_SLOT_COUNT, PbrTextureSources, StylizedTextureSources, UnlitTextureSources,
};
use crate::pbr::{PbrMaterial, PbrMaterialUniforms};
use crate::stylized::{StylizedMaterial, StylizedMaterialUniforms};
use crate::unlit::{UnlitMaterial, UnlitMaterialUniforms};

/// Sealed engine supertrait of [`crate::Material`], carrying type-erased
/// downcasting, pass routing, GPU signatures, texture sources, and uniform
/// packing.
pub trait MaterialEngine: Send + Sync + 'static {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn pipeline_kind(&self) -> MaterialPipelineKind;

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

    /// The group-3 uniform block for `texture_bindings`, packed apart from
    /// the buffer that holds it. `None` for a material outside the built-in
    /// kinds, which has no such block.
    fn gpu_uniforms(
        &self,
        _texture_bindings: &MaterialTextureBindings,
        _profiles: Option<&crate::DiffusionProfileTable>,
    ) -> Option<MaterialUniforms> {
        None
    }
}

/// Engine-side full field bundle for constructing a [`DiffusionProfile`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiffusionProfileData {
    pub scatter_color: Vec3,
    pub scatter_distance: f32,
    pub transmission_tint: Vec3,
    pub ior: f32,
    pub thickness_range: Vec2,
}

impl Default for DiffusionProfileData {
    fn default() -> Self {
        let profile = DiffusionProfile::default();
        Self {
            scatter_color: profile.scatter_color.to_glam(),
            scatter_distance: profile.scatter_distance,
            transmission_tint: profile.transmission_tint.to_glam(),
            ior: profile.ior,
            thickness_range: profile.thickness_range.to_glam(),
        }
    }
}

/// Construct a [`DiffusionProfile`] from engine [`DiffusionProfileData`].
pub fn diffusion_profile_from_data(data: DiffusionProfileData) -> DiffusionProfile {
    DiffusionProfile {
        scatter_color: data.scatter_color.to_script(),
        scatter_distance: data.scatter_distance,
        transmission_tint: data.transmission_tint.to_script(),
        ior: data.ior,
        thickness_range: data.thickness_range.to_script(),
    }
}

pub fn set_diffusion_profile_scatter_color(profile: &mut DiffusionProfile, scatter_color: Vec3) {
    profile.scatter_color = scatter_color.to_script();
}

pub fn set_diffusion_profile_scatter_distance(profile: &mut DiffusionProfile, scatter_distance: f32) {
    profile.scatter_distance = scatter_distance;
}

pub fn set_diffusion_profile_transmission_tint(profile: &mut DiffusionProfile, transmission_tint: Vec3) {
    profile.transmission_tint = transmission_tint.to_script();
}

pub fn set_diffusion_profile_ior(profile: &mut DiffusionProfile, ior: f32) {
    profile.ior = ior;
}

pub fn set_diffusion_profile_thickness_range(profile: &mut DiffusionProfile, thickness_range: Vec2) {
    profile.thickness_range = thickness_range.to_script();
}

/// Validate a [`DiffusionProfile`].
pub fn validate_diffusion_profile(profile: &DiffusionProfile) -> Result<(), InvalidDiffusionProfile> {
    profile.validate()
}

/// Return per-channel Burley scattering distances of `profile`, in metres.
pub fn diffusion_profile_channel_distances(profile: &DiffusionProfile) -> Vec3 {
    profile.channel_distances().to_glam()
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
