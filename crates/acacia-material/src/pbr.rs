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

use crate::engine::MaterialEngine;
use crate::material::{
    AlphaMode, AssetTextureSource, BaseTextureSource, ForwardPipelineLayouts, Material, MaterialGpuSignature,
    MaterialPassInfo, MaterialTextureBindings, MaterialTextureSources, PBR_TEXTURE_BASE_COLOR, PBR_TEXTURE_SLOT_COUNT,
    PbrTextureSources,
};

mod accessors;
mod bind_group;
mod deferred;
pub(super) mod pipeline;
mod parameters {
    include!("../../../bindings/output/pbr_parameters.rs");
}
pub use parameters::{
    Anisotropy, Clearcoat, Eye, Hair, ShadingModel, ShadingPath, Sheen, Specular, Subsurface, Transmission,
};
#[cfg(feature = "shader-authoring")]
mod shader_sources;
mod subsurface;
mod uniforms;

pub use deferred::DeferredLightingPipelineRes;
pub use pipeline::{PbrPass, PbrPipelineRes, PbrVariantKey};
pub use uniforms::PbrMaterialUniforms;

/// Physically based rendering material using metallic-roughness workflow.
#[derive(Debug, Clone)]
pub struct PbrMaterial {
    pub(crate) base_color: Color,
    pub(crate) metallic: f32,
    pub(crate) roughness: f32,
    pub(crate) albedo_texture: Option<Handle<Texture>>,
    pub(crate) albedo_runtime_texture: Option<GpuHandle<RuntimeTexture>>,
    pub(crate) normal_texture: Option<Handle<Texture>>,
    /// Packed occlusion (R), roughness (G), metallic (B).
    pub(crate) metallic_roughness_texture: Option<Handle<Texture>>,
    pub(crate) emissive_color: [f32; 3],
    pub(crate) emissive_texture: Option<Handle<Texture>>,
    pub(crate) normal_scale: f32,
    pub(crate) occlusion_strength: f32,
    pub(crate) emissive_strength: f32,
    pub(crate) alpha_mode: AlphaMode,
    pub(crate) tiling: [f32; 2],
    pub(crate) offset: [f32; 2],
    /// UV rotation in radians about the UV-space origin (0,0). Matches glTF
    /// `KHR_texture_transform` rotation; composed in KHR order (scale, then
    /// rotate, then translate) with `tiling`/`offset`. Default 0.0 is identity.
    pub(crate) uv_rotation: f32,
    pub(crate) double_sided: bool,
    /// Clearcoat lobe (Filament model): a thin dielectric coat over the base
    /// layer with a fixed F0 = 0.04. `clearcoat` is the coat strength (0 = no
    /// coat, the glTF-neutral default) and `clearcoat_roughness` is the coat's
    /// perceptual roughness. Authoring a coat sets `MATERIAL_FLAG_CLEARCOAT` in
    /// `lobe_flags`; the G-buffer holds a coat alone.
    pub(crate) clearcoat: f32,
    pub(crate) clearcoat_roughness: f32,
    /// Packed coat texture: strength in R and roughness in G; missing inputs
    /// are one. The coat normal has its own map. An Eye surface reads them
    /// as its iris instead: the mask in R, the depth in G, and the iris
    /// normal.
    pub(crate) clearcoat_texture: Option<Handle<Texture>>,
    pub(crate) clearcoat_normal_texture: Option<Handle<Texture>>,
    /// Sheen lobe (Charlie distribution + Ashikhmin visibility, following the
    /// Filament / glTF `KHR_materials_sheen` model): a retroreflective grazing
    /// lobe for cloth and fabric. `sheen_color` is the RGB sheen tint (default
    /// black = disabled, the glTF-neutral default) and `sheen_roughness` is the
    /// sheen lobe's perceptual roughness. Authoring a sheen (any color component
    /// `> 0` or a sheen color texture) sets `MATERIAL_FLAG_SHEEN` in `lobe_flags`;
    /// the G-buffer holds a sheen alone.
    pub(crate) sheen_color: [f32; 3],
    pub(crate) sheen_roughness: f32,
    /// Packed sheen tint in RGB (sRGB), roughness in A (linear).
    pub(crate) sheen_color_texture: Option<Handle<Texture>>,
    /// Index of refraction of the dielectric base (glTF `KHR_materials_ior`).
    /// Drives the base F0 = ((ior-1)/(ior+1))^2 and the refraction bend of the
    /// transmission lobe. Default 1.5 (F0 = 0.04) is the glTF-neutral value.
    /// The G-buffer carries the base F0, so it engages no lobe.
    pub(crate) ior: f32,
    /// Specular lobe (glTF `KHR_materials_specular`): `specular` scales the
    /// dielectric specular reflection strength (default 1.0) and
    /// `specular_color` tints the dielectric F0 (default white). Authoring a
    /// non-default specular sets `MATERIAL_FLAG_SPECULAR` in `lobe_flags`,
    /// which routes the opaque draw to the forward path.
    pub(crate) specular: f32,
    pub(crate) specular_color: [f32; 3],
    /// Packed specular F0 tint in RGB (sRGB), strength in A (linear).
    pub(crate) specular_texture: Option<Handle<Texture>>,
    /// Transmission lobe (glTF `KHR_materials_transmission`): fraction of
    /// non-specularly-reflected light that passes through the surface (glass,
    /// liquids). Default 0.0 = fully diffuse. This is light transport through
    /// an opaque-depth surface, NOT alpha blending: alpha mode stays whatever
    /// the material authored (usually opaque). Authoring transmission (> 0 or
    /// a transmission texture) sets `MATERIAL_FLAG_TRANSMISSION`, which routes
    /// the draw to the forward transmissive pass after the scene-color
    /// snapshot.
    pub(crate) transmission: f32,
    /// Packed transmission (R), thickness (G), reserved mask (B).
    pub(crate) transmission_texture: Option<Handle<Texture>>,
    /// Volume extension (glTF `KHR_materials_volume`): `thickness` is the
    /// object-space thickness of the volume beneath the surface (0 = thin
    /// walled), `attenuation_color`/`attenuation_distance` define Beer-Lambert
    /// absorption: light traveling `attenuation_distance` through the medium
    /// is tinted to `attenuation_color`. `attenuation_distance` of 0.0 means
    /// "no absorption" (the serialized form of glTF's +infinity default).
    pub(crate) thickness: f32,
    pub(crate) attenuation_color: [f32; 3],
    pub(crate) attenuation_distance: f32,
    /// Anisotropy extension (glTF `KHR_materials_anisotropy`, Filament
    /// convention): `anisotropy_strength` in [-1, 1] stretches the specular
    /// highlight along the surface tangent frame (0 = isotropic; positive
    /// stretches along the tangent, negative along the bitangent).
    /// `anisotropy_rotation` (radians) rotates the anisotropy direction within
    /// the tangent plane. `anisotropy_texture` supplies a per-texel direction
    /// (RG) and strength multiplier (B). Authoring a non-zero strength or a
    /// texture sets `MATERIAL_FLAG_ANISOTROPY` in `lobe_flags`, which the
    /// G-buffer holds alone; a rotation alone (strength 0, no texture) stays
    /// isotropic.
    pub(crate) anisotropy_strength: f32,
    pub(crate) anisotropy_rotation: f32,
    pub(crate) anisotropy_texture: Option<Handle<Texture>>,
    /// The shading model. `Hair` shades the surface as strands running along
    /// the anisotropy direction, which its rotation and texture set (the
    /// hair flow), with Marschner's lobes as Karis fits them, and leaves
    /// every extension lobe at rest. A Hair surface draws deferred on a
    /// deferred renderer. `Eye` refracts the view through a cornea onto an
    /// iris below it, which the coat textures lay out, and shades the iris
    /// with its own normal under the cornea's reflection; it also draws
    /// deferred.
    pub(crate) shading_model: ShadingModel,
    /// Hair strands: `hair_specular` scales the reflection off the cuticle
    /// (0.5 leaves it as fitted), `hair_shift` tilts the cuticle scales
    /// and so shifts the lobes along the strand, and `hair_scatter` adds
    /// the light scattered between strands.
    pub(crate) hair_specular: f32,
    pub(crate) hair_shift: f32,
    pub(crate) hair_scatter: f32,
    /// The eye: `cornea_ior` bends the view into the cornea and sets its
    /// reflectance in place of `ior`, and `iris_depth` is how far the iris
    /// lies below the cornea, in texture coordinates, scaled by the depth
    /// the coat texture holds. A depth of 0 leaves the iris on the surface.
    pub(crate) cornea_ior: f32,
    pub(crate) iris_depth: f32,
    /// Profile shared by surfaces with the same subsurface transport.
    pub(crate) diffusion_profile: Option<Handle<crate::DiffusionProfile>>,
    /// Fraction of diffuse light scattered below the surface, in [0, 1].
    pub(crate) subsurface_mask: f32,
    /// Normalized thickness within the profile's metre-valued range.
    pub(crate) subsurface_thickness: f32,
    /// Active material-extension lobe bits (subset of `MATERIAL_LOBE_FLAGS`).
    /// Zero for a plain metallic-roughness material, which keeps the deferred
    /// G-buffer routing and byte-identical output. A specular or transmission
    /// bit, or more than one of the clearcoat, sheen and anisotropy bits,
    /// routes the opaque draw to the forward-extended path. Every bit is OR'd
    /// into the shader's `texture_flags.y` word so the corresponding lobe
    /// branch runs.
    /// The loader sets these bits from authored extension parameters and
    /// textures. A Hair surface keeps them but neither routes nor shades
    /// with them.
    pub(crate) lobe_flags: u32,
    /// Packed slot order: base+alpha, normal, ORM, emissive, coat, coat normal,
    /// sheen, specular, volume, anisotropy. These use four shared GPU samplers.
    pub(crate) samplers: [TextureSampler; PBR_TEXTURE_SLOT_COUNT],
}

impl acacia_core::Resource for PbrMaterial {}
impl Asset for PbrMaterial {
    const TYPE_NAME: &'static str = "acacia.material.pbrmaterial";
}

impl MaterialEngine for PbrMaterial {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn pipeline_kind(&self) -> MaterialPipelineKind {
        MaterialPipelineKind::Pbr
    }
    fn pass_info(&self) -> MaterialPassInfo {
        MaterialPassInfo::for_builtin_with_lobes(
            MaterialPipelineKind::Pbr,
            self.alpha_mode,
            Material::has_forward_lobes(self),
            Material::has_transmission(self),
        )
    }
    fn set_base_runtime_texture(&mut self, texture: Option<GpuHandle<RuntimeTexture>>) {
        self.albedo_runtime_texture = texture;
    }
    fn texture_sources(&self) -> MaterialTextureSources<'_> {
        MaterialTextureSources::Pbr(PbrTextureSources {
            base: BaseTextureSource {
                asset: self.albedo_texture.as_ref(),
                runtime: self.albedo_runtime_texture,
                sampler: self.samplers[0],
            },
            normal: AssetTextureSource {
                asset: self.normal_texture.as_ref(),
                sampler: self.samplers[1],
            },
            metallic_roughness: AssetTextureSource {
                asset: self.metallic_roughness_texture.as_ref(),
                sampler: self.samplers[2],
            },
            emissive: AssetTextureSource {
                asset: self.emissive_texture.as_ref(),
                sampler: self.samplers[3],
            },
            clearcoat: AssetTextureSource {
                asset: self.clearcoat_texture.as_ref(),
                sampler: self.samplers[4],
            },
            clearcoat_normal: AssetTextureSource {
                asset: self.clearcoat_normal_texture.as_ref(),
                sampler: self.samplers[5],
            },
            sheen_color: AssetTextureSource {
                asset: self.sheen_color_texture.as_ref(),
                sampler: self.samplers[6],
            },
            specular: AssetTextureSource {
                asset: self.specular_texture.as_ref(),
                sampler: self.samplers[7],
            },
            transmission: AssetTextureSource {
                asset: self.transmission_texture.as_ref(),
                sampler: self.samplers[8],
            },
            anisotropy: AssetTextureSource {
                asset: self.anisotropy_texture.as_ref(),
                sampler: self.samplers[9],
            },
        })
    }
    fn gpu_signature_for_textures(
        &self,
        texture_bindings: &MaterialTextureBindings,
        profiles: Option<&crate::DiffusionProfileTable>,
    ) -> MaterialGpuSignature {
        MaterialGpuSignature::new(
            MaterialPipelineKind::Pbr,
            self.alpha_mode,
            texture_bindings,
            &[
                self.base_color.r,
                self.base_color.g,
                self.base_color.b,
                self.base_color.a,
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
                self.shading_model as u32 as f32,
                self.hair_specular,
                self.hair_shift,
                self.hair_scatter,
                self.cornea_ior,
                self.iris_depth,
                self.subsurface_mask,
                self.subsurface_thickness,
                f32::from(self.diffusion_profile_slot(profiles)),
            ],
        )
        .with_material_flags(
            self.lobe_flags
                | if self.double_sided {
                    crate::material::MATERIAL_FLAG_DOUBLE_SIDED
                } else {
                    0
                },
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
        _texture_ready: bool,
    ) -> Option<(GpuBufferId, GpuBindGroupId)> {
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
            None, // clearcoat
            None, // clearcoat normal
            None, // sheen color
            None, // specular
            None, // transmission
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
        layout: GpuBindGroupLayoutId,
        texture_bindings: MaterialTextureBindings,
        profiles: Option<&crate::DiffusionProfileTable>,
    ) -> Option<(GpuBufferId, GpuBindGroupId)> {
        let MaterialTextureBindings::Pbr(texture_bindings) = texture_bindings else {
            panic!("PBR material received non-PBR texture bindings");
        };
        let uniforms = self.resolved_uniforms(texture_bindings.ready_mask(), profiles);
        Some(Self::create_bind_group_raw_full(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            &uniforms,
            texture_bindings.base.texture,
            texture_bindings.sampler_handles(),
            Some(texture_bindings.normal.texture),
            Some(texture_bindings.emissive.texture),
            Some(texture_bindings.metallic_roughness.texture),
            Some(texture_bindings.clearcoat.texture),
            Some(texture_bindings.clearcoat_normal.texture),
            Some(texture_bindings.sheen_color.texture),
            Some(texture_bindings.specular.texture),
            Some(texture_bindings.transmission.texture),
            Some(texture_bindings.anisotropy.texture),
        ))
    }
}

impl Material for PbrMaterial {
    fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }
    fn double_sided(&self) -> bool {
        self.double_sided
    }
    fn has_forward_lobes(&self) -> bool {
        use crate::material::{MATERIAL_LOBE_FLAGS, MATERIAL_SLAB_LOBE_FLAGS};
        if self.shading_model != ShadingModel::Standard {
            return false;
        }
        let lobes = self.lobe_flags & MATERIAL_LOBE_FLAGS;
        let slab = lobes & MATERIAL_SLAB_LOBE_FLAGS;
        lobes != slab || slab.count_ones() > 1
    }
    fn has_transmission(&self) -> bool {
        self.shading_model == ShadingModel::Standard
            && self.lobe_flags & crate::material::MATERIAL_FLAG_TRANSMISSION != 0
    }
}

impl PbrMaterial {
    pub(crate) fn normalize_samplers(&mut self) {
        let bound = [
            self.albedo_texture.is_some(),
            self.normal_texture.is_some(),
            self.metallic_roughness_texture.is_some(),
            self.emissive_texture.is_some(),
            self.clearcoat_texture.is_some(),
            self.clearcoat_normal_texture.is_some(),
            self.sheen_color_texture.is_some(),
            self.specular_texture.is_some(),
            self.transmission_texture.is_some(),
            self.anisotropy_texture.is_some(),
        ];
        let mut collapsed = false;
        for group in 0..4 {
            let selected = (0..PBR_TEXTURE_SLOT_COUNT)
                .find(|&slot| crate::material::PBR_SAMPLER_SLOTS[slot] == group && bound[slot])
                .unwrap_or(group);
            let sampler = self.samplers[selected];
            for (slot, present) in bound.iter().enumerate() {
                if crate::material::PBR_SAMPLER_SLOTS[slot] == group {
                    collapsed |= *present && self.samplers[slot] != sampler;
                    self.samplers[slot] = sampler;
                }
            }
        }
        if collapsed {
            tracing::warn!(
                "PBR texture samplers differ within shared bindings; using the first bound slot in each group"
            );
        }
    }
}

impl Default for PbrMaterial {
    fn default() -> Self {
        let clearcoat = Clearcoat::default();
        let sheen = Sheen::default();
        let specular = Specular::default();
        let anisotropy = Anisotropy::default();
        let transmission = Transmission::default();
        let hair = Hair::default();
        let eye = Eye::default();
        let subsurface = Subsurface::default();
        Self {
            base_color: Color::WHITE,
            metallic: 0.0,
            roughness: 0.5,
            albedo_texture: None,
            albedo_runtime_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            emissive_color: [0.0, 0.0, 0.0],
            emissive_texture: None,
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            emissive_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            uv_rotation: 0.0,
            double_sided: false,
            clearcoat: clearcoat.factor,
            clearcoat_roughness: clearcoat.roughness,
            clearcoat_texture: clearcoat.texture_asset,
            clearcoat_normal_texture: clearcoat.normal_texture_asset,
            sheen_color: sheen.color,
            sheen_roughness: sheen.roughness,
            sheen_color_texture: sheen.texture_asset,
            ior: specular.ior,
            specular: specular.factor,
            specular_color: specular.color,
            specular_texture: specular.texture_asset,
            transmission: transmission.factor,
            transmission_texture: transmission.texture_asset,
            thickness: transmission.thickness,
            attenuation_color: transmission.attenuation_color,
            attenuation_distance: transmission.attenuation_distance,
            anisotropy_strength: anisotropy.strength,
            anisotropy_rotation: anisotropy.rotation,
            anisotropy_texture: anisotropy.texture_asset,
            shading_model: ShadingModel::Standard,
            hair_specular: hair.specular,
            hair_shift: hair.shift,
            hair_scatter: hair.scatter,
            cornea_ior: eye.cornea_ior,
            iris_depth: eye.iris_depth,
            diffusion_profile: subsurface.profile,
            subsurface_mask: subsurface.mask,
            subsurface_thickness: subsurface.thickness,
            lobe_flags: 0,
            samplers: [TextureSampler::default(); PBR_TEXTURE_SLOT_COUNT],
        }
    }
}

#[cfg(test)]
#[path = "tests/pbr/mod.rs"]
mod tests;
