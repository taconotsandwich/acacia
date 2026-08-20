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
    AlphaMode, ForwardPipelineLayouts, Material, MaterialGpuSignature, MaterialPipelineKind,
    MaterialTextureBindings, TextureSampler, PBR_TEXTURE_BASE_COLOR, PBR_TEXTURE_SLOT_COUNT,
};

mod bind_group;
mod deferred;
mod pipeline;
#[cfg(feature = "shader-authoring")]
mod shader_sources;
mod uniforms;

pub use deferred::DeferredLightingPipelineRes;
pub use pipeline::PbrPipelineRes;
pub use uniforms::PbrMaterialUniforms;

/// Physically based rendering material using metallic-roughness workflow.
#[derive(Debug, Clone)]
pub struct PbrMaterial {
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub albedo_texture: Option<Handle<Texture>>,
    pub albedo_runtime_texture: Option<GpuHandle<RuntimeTexture>>,
    pub normal_texture: Option<Handle<Texture>>,
    pub metallic_roughness_texture: Option<Handle<Texture>>,
    pub occlusion_texture: Option<Handle<Texture>>,
    pub emissive_color: [f32; 3],
    pub emissive_texture: Option<Handle<Texture>>,
    pub alpha_texture: Option<Handle<Texture>>,
    pub normal_scale: f32,
    pub occlusion_strength: f32,
    pub emissive_strength: f32,
    pub alpha_mode: AlphaMode,
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
    /// UV rotation in radians about the UV-space origin (0,0). Matches glTF
    /// `KHR_texture_transform` rotation; composed in KHR order (scale, then
    /// rotate, then translate) with `tiling`/`offset`. Default 0.0 is identity.
    pub uv_rotation: f32,
    pub double_sided: bool,
    /// Clearcoat lobe (Filament model): a thin dielectric coat over the base
    /// layer with a fixed F0 = 0.04. `clearcoat` is the coat strength (0 = no
    /// coat, the glTF-neutral default) and `clearcoat_roughness` is the coat's
    /// perceptual roughness. Authoring a coat sets `MATERIAL_FLAG_CLEARCOAT` in
    /// `lobe_flags`, which routes the opaque draw to the forward path.
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    /// Optional clearcoat textures. `clearcoat_texture` modulates the coat
    /// strength (R channel), `clearcoat_roughness_texture` the coat roughness
    /// (G channel), and `clearcoat_normal_texture` supplies an independent coat
    /// normal (defaults to the geometric normal when absent).
    pub clearcoat_texture: Option<Handle<Texture>>,
    pub clearcoat_roughness_texture: Option<Handle<Texture>>,
    pub clearcoat_normal_texture: Option<Handle<Texture>>,
    /// Sheen lobe (Charlie distribution + Ashikhmin visibility, following the
    /// Filament / glTF `KHR_materials_sheen` model): a retroreflective grazing
    /// lobe for cloth and fabric. `sheen_color` is the RGB sheen tint (default
    /// black = disabled, the glTF-neutral default) and `sheen_roughness` is the
    /// sheen lobe's perceptual roughness. Authoring a sheen (any color component
    /// `> 0` or a sheen color texture) sets `MATERIAL_FLAG_SHEEN` in `lobe_flags`,
    /// which routes the opaque draw to the forward path.
    pub sheen_color: [f32; 3],
    pub sheen_roughness: f32,
    /// Optional sheen textures. `sheen_color_texture` modulates the sheen tint
    /// (RGB) and `sheen_roughness_texture` the sheen roughness (A channel, glTF
    /// convention).
    pub sheen_color_texture: Option<Handle<Texture>>,
    pub sheen_roughness_texture: Option<Handle<Texture>>,
    /// Index of refraction of the dielectric base (glTF `KHR_materials_ior`).
    /// Drives the base F0 = ((ior-1)/(ior+1))^2 and the refraction bend of the
    /// transmission lobe. Default 1.5 (F0 = 0.04) is the glTF-neutral value.
    pub ior: f32,
    /// Specular lobe (glTF `KHR_materials_specular`): `specular` scales the
    /// dielectric specular reflection strength (default 1.0) and
    /// `specular_color` tints the dielectric F0 (default white). Authoring a
    /// non-default specular (or a non-default `ior`) sets
    /// `MATERIAL_FLAG_SPECULAR` in `lobe_flags`, which routes the opaque draw
    /// to the forward path.
    pub specular: f32,
    pub specular_color: [f32; 3],
    /// Optional combined specular texture: F0 tint in RGB, strength factor in
    /// A (the loader binds `specular_color_texture` here when both it and
    /// `specular_texture` are authored, matching the glTF convention where the
    /// two references usually point at the same image).
    pub specular_texture: Option<Handle<Texture>>,
    /// Transmission lobe (glTF `KHR_materials_transmission`): fraction of
    /// non-specularly-reflected light that passes through the surface (glass,
    /// liquids). Default 0.0 = fully diffuse. This is light transport through
    /// an opaque-depth surface, NOT alpha blending: alpha mode stays whatever
    /// the material authored (usually opaque). Authoring transmission (> 0 or
    /// a transmission texture) sets `MATERIAL_FLAG_TRANSMISSION`, which routes
    /// the draw to the forward transmissive pass after the scene-color
    /// snapshot.
    pub transmission: f32,
    pub transmission_texture: Option<Handle<Texture>>,
    /// Volume extension (glTF `KHR_materials_volume`): `thickness` is the
    /// object-space thickness of the volume beneath the surface (0 = thin
    /// walled), `attenuation_color`/`attenuation_distance` define Beer-Lambert
    /// absorption: light traveling `attenuation_distance` through the medium
    /// is tinted to `attenuation_color`. `attenuation_distance` of 0.0 means
    /// "no absorption" (the serialized form of glTF's +infinity default).
    pub thickness: f32,
    pub thickness_texture: Option<Handle<Texture>>,
    pub attenuation_color: [f32; 3],
    pub attenuation_distance: f32,
    /// Anisotropy extension (glTF `KHR_materials_anisotropy`, Filament
    /// convention): `anisotropy_strength` in [-1, 1] stretches the specular
    /// highlight along the surface tangent frame (0 = isotropic; positive
    /// stretches along the tangent, negative along the bitangent).
    /// `anisotropy_rotation` (radians) rotates the anisotropy direction within
    /// the tangent plane. `anisotropy_texture` supplies a per-texel direction
    /// (RG) and strength multiplier (B). Authoring a non-zero strength or a
    /// texture sets `MATERIAL_FLAG_ANISOTROPY` in `lobe_flags`, routing the
    /// opaque draw to the forward-extended path; a rotation alone (strength 0,
    /// no texture) stays isotropic and keeps deferred routing.
    pub anisotropy_strength: f32,
    pub anisotropy_rotation: f32,
    pub anisotropy_texture: Option<Handle<Texture>>,
    /// Active material-extension lobe bits (subset of `MATERIAL_LOBE_FLAGS`).
    /// Zero for a plain metallic-roughness material, which keeps the deferred
    /// G-buffer routing and byte-identical output. Any lobe bit set here routes
    /// the opaque draw to the forward-extended path and is OR'd into the
    /// shader's `texture_flags.y` word so the corresponding lobe branch runs.
    /// The forward extension commits set these bits when their parameters are
    /// authored; until then the field stays 0.
    pub lobe_flags: u32,
    /// Authored per-slot GPU samplers, indexed by PBR texture slot
    /// (0=base_color, 1=normal, 2=metallic_roughness, 3=occlusion, 4=emissive,
    /// 5=alpha, 6=clearcoat, 7=clearcoat_roughness, 8=clearcoat_normal,
    /// 9=sheen_color, 10=sheen_roughness, 11=specular, 12=transmission,
    /// 13=thickness, 14=anisotropy). Loader normalization makes slots 11-14
    /// identical because those four textures share one hardware sampler.
    pub samplers: [TextureSampler; PBR_TEXTURE_SLOT_COUNT],
}

impl acacia_core::Resource for PbrMaterial {}
impl Asset for PbrMaterial {
    const TYPE_NAME: &'static str = "acacia.material.pbrmaterial";
}

impl Material for PbrMaterial {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn pipeline_kind(&self) -> MaterialPipelineKind {
        MaterialPipelineKind::Pbr
    }
    fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }
    fn double_sided(&self) -> bool {
        self.double_sided
    }
    fn has_extension_lobes(&self) -> bool {
        self.lobe_flags & crate::material::MATERIAL_LOBE_FLAGS != 0
    }
    fn has_transmission(&self) -> bool {
        self.lobe_flags & crate::material::MATERIAL_FLAG_TRANSMISSION != 0
    }
    fn base_texture(&self) -> Option<&Handle<Texture>> {
        self.albedo_texture.as_ref()
    }
    fn base_runtime_texture(&self) -> Option<GpuHandle<RuntimeTexture>> {
        self.albedo_runtime_texture
    }
    fn set_base_runtime_texture(&mut self, texture: Option<GpuHandle<RuntimeTexture>>) {
        self.albedo_runtime_texture = texture;
    }
    fn normal_texture(&self) -> Option<&Handle<Texture>> {
        self.normal_texture.as_ref()
    }
    fn metallic_roughness_texture(&self) -> Option<&Handle<Texture>> {
        self.metallic_roughness_texture.as_ref()
    }
    fn occlusion_texture(&self) -> Option<&Handle<Texture>> {
        self.occlusion_texture.as_ref()
    }
    fn emissive_texture(&self) -> Option<&Handle<Texture>> {
        self.emissive_texture.as_ref()
    }
    fn alpha_texture(&self) -> Option<&Handle<Texture>> {
        self.alpha_texture.as_ref()
    }
    fn clearcoat_texture(&self) -> Option<&Handle<Texture>> {
        self.clearcoat_texture.as_ref()
    }
    fn clearcoat_roughness_texture(&self) -> Option<&Handle<Texture>> {
        self.clearcoat_roughness_texture.as_ref()
    }
    fn clearcoat_normal_texture(&self) -> Option<&Handle<Texture>> {
        self.clearcoat_normal_texture.as_ref()
    }
    fn sheen_color_texture(&self) -> Option<&Handle<Texture>> {
        self.sheen_color_texture.as_ref()
    }
    fn sheen_roughness_texture(&self) -> Option<&Handle<Texture>> {
        self.sheen_roughness_texture.as_ref()
    }
    fn specular_texture(&self) -> Option<&Handle<Texture>> {
        self.specular_texture.as_ref()
    }
    fn transmission_texture(&self) -> Option<&Handle<Texture>> {
        self.transmission_texture.as_ref()
    }
    fn thickness_texture(&self) -> Option<&Handle<Texture>> {
        self.thickness_texture.as_ref()
    }
    fn anisotropy_texture(&self) -> Option<&Handle<Texture>> {
        self.anisotropy_texture.as_ref()
    }
    fn texture_samplers(&self) -> [TextureSampler; PBR_TEXTURE_SLOT_COUNT] {
        self.samplers
    }
    fn gpu_signature(&self, texture_ready: bool, texture_version: u64) -> MaterialGpuSignature {
        let mut texture_versions = [0; crate::material::PBR_TEXTURE_SLOT_COUNT];
        texture_versions[0] = texture_version;
        let texture_ready_mask = if texture_ready {
            PBR_TEXTURE_BASE_COLOR
        } else {
            0
        };
        MaterialGpuSignature::new_with_texture_maps(
            MaterialPipelineKind::Pbr,
            self.alpha_mode,
            self.albedo_texture.as_ref().map(Handle::id),
            self.normal_texture.as_ref().map(Handle::id),
            self.metallic_roughness_texture.as_ref().map(Handle::id),
            self.occlusion_texture.as_ref().map(Handle::id),
            self.emissive_texture.as_ref().map(Handle::id),
            self.alpha_texture.as_ref().map(Handle::id),
            self.albedo_runtime_texture.map(|texture| texture.to_bits()),
            texture_ready,
            texture_version,
            texture_ready_mask,
            texture_versions,
            &[
                self.base_color[0],
                self.base_color[1],
                self.base_color[2],
                self.base_color[3],
                self.metallic,
                self.roughness,
                self.emissive_color[0],
                self.emissive_color[1],
                self.emissive_color[2],
                self.normal_scale,
                self.occlusion_strength,
                self.emissive_strength,
                self.tiling[0],
                self.tiling[1],
                self.offset[0],
                self.offset[1],
                self.uv_rotation,
                self.clearcoat,
                self.clearcoat_roughness,
                self.sheen_color[0],
                self.sheen_color[1],
                self.sheen_color[2],
                self.sheen_roughness,
                self.specular,
                self.specular_color[0],
                self.specular_color[1],
                self.specular_color[2],
                self.transmission,
                self.thickness,
                self.ior,
                self.attenuation_color[0],
                self.attenuation_color[1],
                self.attenuation_color[2],
                self.attenuation_distance,
                self.anisotropy_strength,
                self.anisotropy_rotation,
            ],
        )
    }
    fn gpu_signature_for_textures(
        &self,
        texture_bindings: &MaterialTextureBindings,
    ) -> MaterialGpuSignature {
        MaterialGpuSignature::new_with_texture_maps(
            MaterialPipelineKind::Pbr,
            self.alpha_mode,
            self.albedo_texture.as_ref().map(Handle::id),
            self.normal_texture.as_ref().map(Handle::id),
            self.metallic_roughness_texture.as_ref().map(Handle::id),
            self.occlusion_texture.as_ref().map(Handle::id),
            self.emissive_texture.as_ref().map(Handle::id),
            self.alpha_texture.as_ref().map(Handle::id),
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
                self.metallic,
                self.roughness,
                self.emissive_color[0],
                self.emissive_color[1],
                self.emissive_color[2],
                self.normal_scale,
                self.occlusion_strength,
                self.emissive_strength,
                self.tiling[0],
                self.tiling[1],
                self.offset[0],
                self.offset[1],
                self.uv_rotation,
                self.clearcoat,
                self.clearcoat_roughness,
                self.sheen_color[0],
                self.sheen_color[1],
                self.sheen_color[2],
                self.sheen_roughness,
                self.specular,
                self.specular_color[0],
                self.specular_color[1],
                self.specular_color[2],
                self.transmission,
                self.thickness,
                self.ior,
                self.attenuation_color[0],
                self.attenuation_color[1],
                self.attenuation_color[2],
                self.attenuation_distance,
                self.anisotropy_strength,
                self.anisotropy_rotation,
            ],
        )
        .with_texture_bindings(texture_bindings)
    }
    fn create_gpu_bind_group(
        &self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        texture: TextureHandle,
        sampler: SamplerHandle,
        _texture_ready: bool,
    ) -> Option<(BufferHandle, BindGroupHandle)> {
        let mut uniforms = self.to_uniforms();
        if _texture_ready {
            uniforms.texture_flags[0] |= PBR_TEXTURE_BASE_COLOR;
        }
        Some(Self::create_bind_group_raw_full(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            &uniforms,
            texture,
            [sampler; PBR_TEXTURE_SLOT_COUNT],
            None, // normal
            None, // emissive
            None, // metallic-roughness
            None, // occlusion
            None, // alpha
            None, // clearcoat
            None, // clearcoat roughness
            None, // clearcoat normal
            None, // sheen color
            None, // sheen roughness
            None, // specular
            None, // transmission
            None, // thickness
            None, // anisotropy
        ))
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
            texture_bindings.samplers,
            Some(texture_bindings.normal),
            Some(texture_bindings.emissive),
            Some(texture_bindings.metallic_roughness),
            Some(texture_bindings.occlusion),
            Some(texture_bindings.alpha),
            Some(texture_bindings.clearcoat),
            Some(texture_bindings.clearcoat_roughness),
            Some(texture_bindings.clearcoat_normal),
            Some(texture_bindings.sheen_color),
            Some(texture_bindings.sheen_roughness),
            Some(texture_bindings.specular),
            Some(texture_bindings.transmission),
            Some(texture_bindings.thickness),
            Some(texture_bindings.anisotropy),
        ))
    }
}

impl Default for PbrMaterial {
    fn default() -> Self {
        Self {
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.0,
            roughness: 0.5,
            albedo_texture: None,
            albedo_runtime_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            occlusion_texture: None,
            emissive_color: [0.0, 0.0, 0.0],
            emissive_texture: None,
            alpha_texture: None,
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            emissive_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            uv_rotation: 0.0,
            double_sided: false,
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            clearcoat_texture: None,
            clearcoat_roughness_texture: None,
            clearcoat_normal_texture: None,
            sheen_color: [0.0, 0.0, 0.0],
            sheen_roughness: 0.0,
            sheen_color_texture: None,
            sheen_roughness_texture: None,
            ior: 1.5,
            specular: 1.0,
            specular_color: [1.0, 1.0, 1.0],
            specular_texture: None,
            transmission: 0.0,
            transmission_texture: None,
            thickness: 0.0,
            thickness_texture: None,
            attenuation_color: [1.0, 1.0, 1.0],
            attenuation_distance: 0.0,
            anisotropy_strength: 0.0,
            anisotropy_rotation: 0.0,
            anisotropy_texture: None,
            lobe_flags: 0,
            samplers: [TextureSampler::default(); PBR_TEXTURE_SLOT_COUNT],
        }
    }
}

#[cfg(test)]
#[path = "tests/pbr/mod.rs"]
mod tests;
