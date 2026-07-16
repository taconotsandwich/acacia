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
    TextureSampler, PBR_TEXTURE_BASE_COLOR, PBR_TEXTURE_SLOT_COUNT,
};

/// Physically based rendering material using metallic-roughness workflow.
#[derive(Debug, Clone)]
pub struct PbrMaterial {
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub albedo_texture: Option<Handle<Image>>,
    pub albedo_runtime_texture: Option<GpuHandle<RuntimeTexture>>,
    pub normal_texture: Option<Handle<Image>>,
    pub metallic_roughness_texture: Option<Handle<Image>>,
    pub occlusion_texture: Option<Handle<Image>>,
    pub emissive_color: [f32; 3],
    pub emissive_texture: Option<Handle<Image>>,
    pub alpha_texture: Option<Handle<Image>>,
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
    pub clearcoat_texture: Option<Handle<Image>>,
    pub clearcoat_roughness_texture: Option<Handle<Image>>,
    pub clearcoat_normal_texture: Option<Handle<Image>>,
    /// Sheen lobe (Charlie distribution + Ashikhmin visibility, following the
    /// Filament / glTF `KHR_materials_sheen` model): a retroreflective grazing
    /// lobe for cloth and fabric. `sheen_color` is the RGB sheen tint (default
    /// black = disabled, the glTF-neutral default) and `sheen_roughness` is the
    /// sheen lobe's perceptual roughness. Authoring a sheen (any color component
    /// > 0 or a sheen color texture) sets `MATERIAL_FLAG_SHEEN` in `lobe_flags`,
    /// which routes the opaque draw to the forward path.
    pub sheen_color: [f32; 3],
    pub sheen_roughness: f32,
    /// Optional sheen textures. `sheen_color_texture` modulates the sheen tint
    /// (RGB) and `sheen_roughness_texture` the sheen roughness (A channel, glTF
    /// convention).
    pub sheen_color_texture: Option<Handle<Image>>,
    pub sheen_roughness_texture: Option<Handle<Image>>,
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
    pub specular_texture: Option<Handle<Image>>,
    /// Transmission lobe (glTF `KHR_materials_transmission`): fraction of
    /// non-specularly-reflected light that passes through the surface (glass,
    /// liquids). Default 0.0 = fully diffuse. This is light transport through
    /// an opaque-depth surface, NOT alpha blending: alpha mode stays whatever
    /// the material authored (usually opaque). Authoring transmission (> 0 or
    /// a transmission texture) sets `MATERIAL_FLAG_TRANSMISSION`, which routes
    /// the draw to the forward transmissive pass after the scene-color
    /// snapshot.
    pub transmission: f32,
    pub transmission_texture: Option<Handle<Image>>,
    /// Volume extension (glTF `KHR_materials_volume`): `thickness` is the
    /// object-space thickness of the volume beneath the surface (0 = thin
    /// walled), `attenuation_color`/`attenuation_distance` define Beer-Lambert
    /// absorption: light traveling `attenuation_distance` through the medium
    /// is tinted to `attenuation_color`. `attenuation_distance` of 0.0 means
    /// "no absorption" (the serialized form of glTF's +infinity default).
    pub thickness: f32,
    pub thickness_texture: Option<Handle<Image>>,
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
    pub anisotropy_texture: Option<Handle<Image>>,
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
impl Asset for PbrMaterial {}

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
        self.metallic_roughness_texture.as_ref()
    }
    fn occlusion_texture(&self) -> Option<&Handle<Image>> {
        self.occlusion_texture.as_ref()
    }
    fn emissive_texture(&self) -> Option<&Handle<Image>> {
        self.emissive_texture.as_ref()
    }
    fn alpha_texture(&self) -> Option<&Handle<Image>> {
        self.alpha_texture.as_ref()
    }
    fn clearcoat_texture(&self) -> Option<&Handle<Image>> {
        self.clearcoat_texture.as_ref()
    }
    fn clearcoat_roughness_texture(&self) -> Option<&Handle<Image>> {
        self.clearcoat_roughness_texture.as_ref()
    }
    fn clearcoat_normal_texture(&self) -> Option<&Handle<Image>> {
        self.clearcoat_normal_texture.as_ref()
    }
    fn sheen_color_texture(&self) -> Option<&Handle<Image>> {
        self.sheen_color_texture.as_ref()
    }
    fn sheen_roughness_texture(&self) -> Option<&Handle<Image>> {
        self.sheen_roughness_texture.as_ref()
    }
    fn specular_texture(&self) -> Option<&Handle<Image>> {
        self.specular_texture.as_ref()
    }
    fn transmission_texture(&self) -> Option<&Handle<Image>> {
        self.transmission_texture.as_ref()
    }
    fn thickness_texture(&self) -> Option<&Handle<Image>> {
        self.thickness_texture.as_ref()
    }
    fn anisotropy_texture(&self) -> Option<&Handle<Image>> {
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

/// GPU-side uniform data for a PBR material.
/// Must match the `PbrMaterialUniforms` struct in `pbr/gbuffer.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PbrMaterialUniforms {
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub alpha_cutoff: f32,
    pub _padding0: f32,
    pub emissive_color: [f32; 3],
    pub _padding1: f32,
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
    pub normal_scale: f32,
    pub occlusion_strength: f32,
    pub emissive_strength: f32,
    /// UV rotation in radians (glTF `KHR_texture_transform` convention). Occupies
    /// the former `_padding2` slot, so a default 0.0 keeps the bytes identical.
    pub uv_rotation: f32,
    pub texture_flags: [u32; 4],
    // --- Material-extension lobe block (bytes 96..176) ----------------------
    //
    // Five std140 16-byte slots holding the KHR PBR extension parameters that
    // the forward-extended lobe passes (clearcoat, sheen, transmission/volume,
    // specular, anisotropy) consume. `fs_main` (deferred G-buffer) never reads
    // past `texture_flags`, so filling these leaves the deferred output
    // byte-identical. The lobe shader branches that consume them are gated on
    // the `texture_flags.y` lobe bits, so authored-neutral values here never
    // change the shading of materials without the corresponding lobe.
    //
    // slot 6: clearcoat + anisotropy scalars.
    pub clearcoat_factor: f32,
    pub clearcoat_roughness: f32,
    pub anisotropy_strength: f32,
    pub anisotropy_rotation: f32,
    // slot 7: sheen.
    pub sheen_color: [f32; 3],
    pub sheen_roughness: f32,
    // slot 8: specular.
    pub specular_color: [f32; 3],
    pub specular_factor: f32,
    // slot 9: volume attenuation.
    pub attenuation_color: [f32; 3],
    pub attenuation_distance: f32,
    // slot 10: transmission / volume thickness / ior.
    pub transmission_factor: f32,
    pub thickness: f32,
    pub ior: f32,
    pub _lobe_pad: f32,
}

impl PbrMaterial {
    /// Build the GPU uniforms from this material's CPU-side data.
    pub fn to_uniforms(&self) -> PbrMaterialUniforms {
        self.to_uniforms_with_texture_flags(0)
    }

    pub fn to_uniforms_with_texture_flags(&self, texture_flags: u32) -> PbrMaterialUniforms {
        let alpha_cutoff = match self.alpha_mode {
            AlphaMode::Cutoff(c) => c,
            _ => 0.0,
        };
        // texture_flags.y is the material_flags word; bit 0 = double-sided, the
        // upper bits carry the active extension lobe flags (zero for a plain
        // material, so the default byte layout is unchanged).
        let double_sided_flag = if self.double_sided {
            crate::material::MATERIAL_FLAG_DOUBLE_SIDED
        } else {
            0
        };
        let material_flags =
            double_sided_flag | (self.lobe_flags & crate::material::MATERIAL_LOBE_FLAGS);
        PbrMaterialUniforms {
            base_color: self.base_color,
            metallic: self.metallic,
            roughness: self.roughness,
            alpha_cutoff,
            _padding0: 0.0,
            emissive_color: self.emissive_color,
            _padding1: 0.0,
            tiling: self.tiling,
            offset: self.offset,
            normal_scale: self.normal_scale,
            occlusion_strength: self.occlusion_strength,
            emissive_strength: self.emissive_strength,
            uv_rotation: self.uv_rotation,
            texture_flags: [texture_flags, material_flags, 0, 0],
            // Clearcoat lobe scalars: the coat strength and coat roughness the
            // forward BRDF reads when `MATERIAL_FLAG_CLEARCOAT` is set. Both are
            // 0.0 for a plain material, so the reserved block stays all-zero and
            // the deferred G-buffer output is byte-identical.
            clearcoat_factor: self.clearcoat,
            clearcoat_roughness: self.clearcoat_roughness,
            // Anisotropy lobe scalars: the highlight-stretch strength (in
            // [-1, 1]) and in-plane rotation the forward BRDF reads when
            // `MATERIAL_FLAG_ANISOTROPY` is set. Strength is 0.0 for a plain
            // material, so the reserved block stays all-zero and the deferred
            // G-buffer output is byte-identical.
            anisotropy_strength: self.anisotropy_strength,
            anisotropy_rotation: self.anisotropy_rotation,
            // Sheen lobe scalars: the sheen tint and sheen roughness the forward
            // BRDF reads when `MATERIAL_FLAG_SHEEN` is set. The tint is black for
            // a plain material, so the reserved block stays all-zero and the
            // deferred G-buffer output is byte-identical.
            sheen_color: self.sheen_color,
            sheen_roughness: self.sheen_roughness,
            // Specular/volume/transmission lobe scalars. The shader branches
            // that read them are gated on `MATERIAL_FLAG_SPECULAR` /
            // `MATERIAL_FLAG_TRANSMISSION`, so authored-neutral values here
            // never change the shading of materials without those lobes.
            specular_color: self.specular_color,
            specular_factor: self.specular,
            attenuation_color: self.attenuation_color,
            attenuation_distance: self.attenuation_distance,
            transmission_factor: self.transmission,
            thickness: self.thickness,
            ior: self.ior,
            _lobe_pad: 0.0,
        }
    }

    /// Build uniforms from raw parameters (used by engine when no full material is available).
    pub fn uniforms_from_params(
        base_color: [f32; 4],
        metallic: f32,
        roughness: f32,
        alpha_cutoff: f32,
    ) -> PbrMaterialUniforms {
        PbrMaterialUniforms {
            base_color,
            metallic,
            roughness,
            alpha_cutoff,
            _padding0: 0.0,
            emissive_color: [0.0, 0.0, 0.0],
            _padding1: 0.0,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            emissive_strength: 1.0,
            uv_rotation: 0.0,
            texture_flags: [0, 0, 0, 0],
            // Lobe block: disabled/neutral on this raw-params path. The lobe
            // flag word above is zero, so no lobe branch ever reads these, but
            // the specular scalars still carry their physically-neutral values
            // (ior 1.5 = F0 0.04, white specular at full strength) rather than
            // zeros so any future unconditional F0 derivation stays correct.
            clearcoat_factor: 0.0,
            clearcoat_roughness: 0.0,
            anisotropy_strength: 0.0,
            anisotropy_rotation: 0.0,
            sheen_color: [0.0, 0.0, 0.0],
            sheen_roughness: 0.0,
            specular_color: [1.0, 1.0, 1.0],
            specular_factor: 1.0,
            attenuation_color: [1.0, 1.0, 1.0],
            attenuation_distance: 0.0,
            transmission_factor: 0.0,
            thickness: 0.0,
            ior: 1.5,
            _lobe_pad: 0.0,
        }
    }

    /// Create the bind group layout for PBR material (group 3):
    /// binding 0 = uniform buffer
    /// binding 1-2 = albedo texture + sampler
    /// binding 3-4 = normal texture + sampler (optional)
    /// binding 5-6 = emissive texture + sampler (optional)
    /// binding 7-8 = metallic-roughness texture + sampler (optional)
    /// binding 9-10 = occlusion texture + sampler (optional)
    /// binding 11-12 = alpha texture + sampler (optional)
    /// binding 13-14 = clearcoat strength texture + sampler (optional)
    /// binding 15-16 = clearcoat roughness texture + sampler (optional)
    /// binding 17-18 = clearcoat normal texture + sampler (optional)
    /// binding 19-20 = sheen color texture + sampler (optional)
    /// binding 21-22 = sheen roughness texture + sampler (optional)
    /// binding 23 = specular texture (F0 color RGB, strength A) (optional)
    /// binding 24 = transmission texture (optional)
    /// binding 25 = thickness texture (optional)
    /// binding 26 = shared sampler for the specular/transmission/thickness/anisotropy slots
    /// binding 27 = anisotropy direction/strength texture (optional)
    ///
    /// 15 sampled textures + 12 samplers total. Slots 11-14 (specular,
    /// transmission, thickness, anisotropy) share the single sampler at binding
    /// 26 to conserve the device's 16-samplers-per-stage budget. When those
    /// source textures author different samplers, the loader chooses the first
    /// bound slot in stable slot order and normalizes all four to it. The
    /// forward transmissive pass binds one more texture + sampler (the
    /// scene-color snapshot in its own group), landing at exactly 16 sampled
    /// textures + 13 samplers for that fragment stage.
    pub fn bind_group_layout(
        gpu: &GpuDevice,
        bind_groups: &mut BindGroupStore,
    ) -> BindGroupLayoutHandle {
        bind_groups.create_layout(
            gpu,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("pbr_material"),
                entries: &[
                    // binding 0: uniform buffer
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
                    // binding 1: albedo texture
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 2: albedo sampler
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    // binding 3: normal texture
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 4: normal sampler
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    // binding 5: emissive texture
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 6: emissive sampler
                    wgpu::BindGroupLayoutEntry {
                        binding: 6,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    // binding 7: metallic-roughness texture
                    wgpu::BindGroupLayoutEntry {
                        binding: 7,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 8: metallic-roughness sampler
                    wgpu::BindGroupLayoutEntry {
                        binding: 8,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    // binding 9: occlusion texture
                    wgpu::BindGroupLayoutEntry {
                        binding: 9,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 10: occlusion sampler
                    wgpu::BindGroupLayoutEntry {
                        binding: 10,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    // binding 11: alpha texture
                    wgpu::BindGroupLayoutEntry {
                        binding: 11,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 12: alpha sampler
                    wgpu::BindGroupLayoutEntry {
                        binding: 12,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    // binding 13: clearcoat strength texture
                    wgpu::BindGroupLayoutEntry {
                        binding: 13,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 14: clearcoat strength sampler
                    wgpu::BindGroupLayoutEntry {
                        binding: 14,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    // binding 15: clearcoat roughness texture
                    wgpu::BindGroupLayoutEntry {
                        binding: 15,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 16: clearcoat roughness sampler
                    wgpu::BindGroupLayoutEntry {
                        binding: 16,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    // binding 17: clearcoat normal texture
                    wgpu::BindGroupLayoutEntry {
                        binding: 17,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 18: clearcoat normal sampler
                    wgpu::BindGroupLayoutEntry {
                        binding: 18,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    // binding 19: sheen color texture
                    wgpu::BindGroupLayoutEntry {
                        binding: 19,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 20: sheen color sampler
                    wgpu::BindGroupLayoutEntry {
                        binding: 20,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    // binding 21: sheen roughness texture
                    wgpu::BindGroupLayoutEntry {
                        binding: 21,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 22: sheen roughness sampler
                    wgpu::BindGroupLayoutEntry {
                        binding: 22,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    // binding 23: specular texture (F0 color RGB, strength A)
                    wgpu::BindGroupLayoutEntry {
                        binding: 23,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 24: transmission texture
                    wgpu::BindGroupLayoutEntry {
                        binding: 24,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 25: thickness texture
                    wgpu::BindGroupLayoutEntry {
                        binding: 25,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 26: shared specular/transmission/thickness/anisotropy sampler
                    wgpu::BindGroupLayoutEntry {
                        binding: 26,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    // binding 27: anisotropy direction/strength texture
                    wgpu::BindGroupLayoutEntry {
                        binding: 27,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            },
        )
    }

    /// Create a bind group for this material's uniforms, texture, and sampler.
    ///
    /// `texture_handle` is the albedo texture or a white fallback.
    /// `sampler_handle` is the sampler to use for the texture.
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
        let texture_flags =
            if self.albedo_texture.is_some() || self.albedo_runtime_texture.is_some() {
                PBR_TEXTURE_BASE_COLOR
            } else {
                0
            };
        let uniforms = self.to_uniforms_with_texture_flags(texture_flags);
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

    /// Create a bind group from raw uniforms (no full PbrMaterial needed).
    /// Optional texture handles (normal, emissive, MR, occlusion) use the albedo
    /// texture as a fallback placeholder when not provided.
    #[allow(clippy::too_many_arguments)]
    pub fn create_bind_group_raw(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        uniforms: &PbrMaterialUniforms,
        texture_handle: TextureHandle,
        sampler_handle: SamplerHandle,
    ) -> (BufferHandle, BindGroupHandle) {
        Self::create_bind_group_raw_full(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            uniforms,
            texture_handle,
            [sampler_handle; PBR_TEXTURE_SLOT_COUNT],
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
        )
    }

    /// Create a bind group with all optional texture slots.
    /// When an optional texture is `None`, the albedo texture is used as a
    /// placeholder to satisfy the bind group layout.
    #[allow(clippy::too_many_arguments)]
    pub fn create_bind_group_raw_full(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        uniforms: &PbrMaterialUniforms,
        albedo_texture: TextureHandle,
        samplers_per_slot: [SamplerHandle; PBR_TEXTURE_SLOT_COUNT],
        normal_texture: Option<TextureHandle>,
        emissive_texture: Option<TextureHandle>,
        mr_texture: Option<TextureHandle>,
        occlusion_texture: Option<TextureHandle>,
        alpha_texture: Option<TextureHandle>,
        clearcoat_texture: Option<TextureHandle>,
        clearcoat_roughness_texture: Option<TextureHandle>,
        clearcoat_normal_texture: Option<TextureHandle>,
        sheen_color_texture: Option<TextureHandle>,
        sheen_roughness_texture: Option<TextureHandle>,
        specular_texture: Option<TextureHandle>,
        transmission_texture: Option<TextureHandle>,
        thickness_texture: Option<TextureHandle>,
        anisotropy_texture: Option<TextureHandle>,
    ) -> (BufferHandle, BindGroupHandle) {
        let data = bytemuck::bytes_of(uniforms);
        let buffer = buffers.create_init(gpu, "pbr_material", data, wgpu::BufferUsages::UNIFORM);

        let normal_tex = normal_texture.unwrap_or(albedo_texture);
        let emissive_tex = emissive_texture.unwrap_or(albedo_texture);
        let mr_tex = mr_texture.unwrap_or(albedo_texture);
        let occlusion_tex = occlusion_texture.unwrap_or(albedo_texture);
        let alpha_tex = alpha_texture.unwrap_or(albedo_texture);
        let clearcoat_tex = clearcoat_texture.unwrap_or(albedo_texture);
        let clearcoat_roughness_tex = clearcoat_roughness_texture.unwrap_or(albedo_texture);
        let clearcoat_normal_tex = clearcoat_normal_texture.unwrap_or(albedo_texture);
        let sheen_color_tex = sheen_color_texture.unwrap_or(albedo_texture);
        let sheen_roughness_tex = sheen_roughness_texture.unwrap_or(albedo_texture);
        let specular_tex = specular_texture.unwrap_or(albedo_texture);
        let transmission_tex = transmission_texture.unwrap_or(albedo_texture);
        let thickness_tex = thickness_texture.unwrap_or(albedo_texture);
        let anisotropy_tex = anisotropy_texture.unwrap_or(albedo_texture);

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
                        handle: samplers_per_slot[0],
                    },
                    BindGroupEntry::TextureView {
                        binding: 3,
                        handle: normal_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 4,
                        handle: samplers_per_slot[1],
                    },
                    BindGroupEntry::TextureView {
                        binding: 5,
                        handle: emissive_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 6,
                        handle: samplers_per_slot[4],
                    },
                    BindGroupEntry::TextureView {
                        binding: 7,
                        handle: mr_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 8,
                        handle: samplers_per_slot[2],
                    },
                    BindGroupEntry::TextureView {
                        binding: 9,
                        handle: occlusion_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 10,
                        handle: samplers_per_slot[3],
                    },
                    BindGroupEntry::TextureView {
                        binding: 11,
                        handle: alpha_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 12,
                        handle: samplers_per_slot[5],
                    },
                    BindGroupEntry::TextureView {
                        binding: 13,
                        handle: clearcoat_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 14,
                        handle: samplers_per_slot[6],
                    },
                    BindGroupEntry::TextureView {
                        binding: 15,
                        handle: clearcoat_roughness_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 16,
                        handle: samplers_per_slot[7],
                    },
                    BindGroupEntry::TextureView {
                        binding: 17,
                        handle: clearcoat_normal_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 18,
                        handle: samplers_per_slot[8],
                    },
                    BindGroupEntry::TextureView {
                        binding: 19,
                        handle: sheen_color_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 20,
                        handle: samplers_per_slot[9],
                    },
                    BindGroupEntry::TextureView {
                        binding: 21,
                        handle: sheen_roughness_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 22,
                        handle: samplers_per_slot[10],
                    },
                    BindGroupEntry::TextureView {
                        binding: 23,
                        handle: specular_tex,
                    },
                    BindGroupEntry::TextureView {
                        binding: 24,
                        handle: transmission_tex,
                    },
                    BindGroupEntry::TextureView {
                        binding: 25,
                        handle: thickness_tex,
                    },
                    // Shared sampler for slots 11-14. The loader normalizes
                    // their authored definitions to one deterministic value,
                    // so binding slot 11's resolved handle is representative.
                    BindGroupEntry::Sampler {
                        binding: 26,
                        handle: samplers_per_slot[11],
                    },
                    BindGroupEntry::TextureView {
                        binding: 27,
                        handle: anisotropy_tex,
                    },
                ],
                buffers,
                textures,
                samplers,
            )
            .expect("failed to create pbr material bind group");
        (buffer, bind_group)
    }

    /// Preprocess the gbuffer geometry shader from `shaders/pbr/gbuffer.wgsl`.
    pub fn gbuffer_shader_source() -> String {
        Self::gbuffer_shader_source_with_defines(&BTreeSet::new())
    }

    /// Preprocess the gbuffer geometry shader with fixed material bindings.
    pub fn gbuffer_shader_source_with_defines(defines: &BTreeSet<String>) -> String {
        let mut provider = InMemorySourceProvider::new();
        provider.insert(
            "shaders/common/constants.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/constants.wgsl")),
        );
        provider.insert(
            "shaders/common/math.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/math.wgsl")),
        );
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
        provider.insert(
            "shaders/pbr/brdf.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/brdf.wgsl")),
        );
        provider.insert(
            "shaders/light/types.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/light/types.wgsl")),
        );
        let root_source = include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/gbuffer.wgsl"));
        let output = preprocess("shaders/pbr/gbuffer.wgsl", root_source, defines, &provider)
            .expect("gbuffer shader preprocessing failed");
        output.wgsl
    }

    /// Preprocess the deferred lighting shader from `shaders/pbr/lighting.wgsl`.
    pub fn lighting_shader_source() -> String {
        Self::lighting_shader_source_with_defines(&BTreeSet::new())
    }

    /// Preprocess the deferred lighting shader with custom defines
    /// (e.g. `HAS_SHADOWS` when shadow data is available).
    pub fn lighting_shader_source_with_defines(defines: &BTreeSet<String>) -> String {
        let mut provider = InMemorySourceProvider::new();
        provider.insert(
            "shaders/common/constants.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/constants.wgsl")),
        );
        provider.insert(
            "shaders/common/math.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/math.wgsl")),
        );
        provider.insert(
            "shaders/pbr/brdf.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/brdf.wgsl")),
        );
        provider.insert(
            "shaders/fullscreen.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/fullscreen.wgsl")),
        );
        let root_source = include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/lighting.wgsl"));
        let output = preprocess("shaders/pbr/lighting.wgsl", root_source, defines, &provider)
            .expect("lighting shader preprocessing failed");
        output.wgsl
    }
}

/// ECS resource holding the PBR gbuffer render pipeline and its bind group layouts.
///
/// Each pipeline is compiled across two orthogonal axes: an `LOD_CROSSFADE`
/// axis (baseline vs. crossfade shader variant) and a cull axis (back-face
/// culling for single-sided materials vs. no culling for double-sided ones).
/// The per-draw selection reads `DrawCommand::crossfade` and
/// `DrawCommand::double_sided`. All variants reuse the same pipeline layout
/// (bind group layouts are identical between variants).
pub struct PbrPipelineRes {
    pub opaque_pipeline: wgpu::RenderPipeline,
    pub transparent_pipeline: wgpu::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::opaque_pipeline`].
    pub opaque_pipeline_crossfade: wgpu::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::transparent_pipeline`].
    pub transparent_pipeline_crossfade: wgpu::RenderPipeline,
    /// Double-sided (cull-disabled) variant of [`Self::opaque_pipeline`].
    pub opaque_pipeline_double_sided: wgpu::RenderPipeline,
    /// Double-sided variant of [`Self::opaque_pipeline_crossfade`].
    pub opaque_pipeline_crossfade_double_sided: wgpu::RenderPipeline,
    /// Double-sided variant of [`Self::transparent_pipeline`].
    pub transparent_pipeline_double_sided: wgpu::RenderPipeline,
    /// Double-sided variant of [`Self::transparent_pipeline_crossfade`].
    pub transparent_pipeline_crossfade_double_sided: wgpu::RenderPipeline,
    /// Forward-opaque pipeline for extension-lobe PBR materials. Shares the
    /// forward (lit) pipeline layout and `fs_forward_main`, but writes only the
    /// `hdr` target with depth-test + depth-write on and no blending, so it
    /// composites opaque geometry over the deferred lighting result. Routed to
    /// only when a material declares extension lobe flags; plain
    /// metallic-roughness PBR still takes the byte-identical G-buffer path.
    pub forward_opaque_pipeline: wgpu::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::forward_opaque_pipeline`].
    pub forward_opaque_pipeline_crossfade: wgpu::RenderPipeline,
    /// Double-sided variant of [`Self::forward_opaque_pipeline`].
    pub forward_opaque_pipeline_double_sided: wgpu::RenderPipeline,
    /// Double-sided variant of [`Self::forward_opaque_pipeline_crossfade`].
    pub forward_opaque_pipeline_crossfade_double_sided: wgpu::RenderPipeline,
    /// Forward-transmissive pipeline for PBR materials with the transmission
    /// lobe (KHR_materials_transmission / _volume / _ior). Same opaque depth
    /// semantics as the forward-opaque family (depth-test + depth-write on,
    /// no blending: transmission is glass, not alpha blending) but renders
    /// with `fs_transmissive` after the scene-color snapshot, with the
    /// snapshot bound as bind group 5.
    pub forward_transmissive_pipeline: wgpu::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::forward_transmissive_pipeline`].
    pub forward_transmissive_pipeline_crossfade: wgpu::RenderPipeline,
    /// Double-sided variant of [`Self::forward_transmissive_pipeline`].
    pub forward_transmissive_pipeline_double_sided: wgpu::RenderPipeline,
    /// Double-sided variant of [`Self::forward_transmissive_pipeline_crossfade`].
    pub forward_transmissive_pipeline_crossfade_double_sided: wgpu::RenderPipeline,
    pub camera_bg_layout: BindGroupLayoutHandle,
    pub light_bg_layout: BindGroupLayoutHandle,
    pub model_bg_layout: BindGroupLayoutHandle,
    pub material_bg_layout: BindGroupLayoutHandle,
    pub instance_bg_layout: BindGroupLayoutHandle,
    /// Layout of the scene-color snapshot bind group (group 5 of the
    /// transmissive pipeline): the mip-pyramided opaque scene texture, its
    /// sampler, and the `SceneColorParams` uniform. Stored raw (not in the
    /// `BindGroupStore`) like the deferred-lighting layouts; the
    /// `SceneColorTarget` resource creates its per-frame bind group from it.
    pub scene_color_bg_layout: wgpu::BindGroupLayout,
    pub empty_bg: wgpu::BindGroup,
}

impl Resource for PbrPipelineRes {}

impl PbrPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        bind_groups: &mut BindGroupStore,
        camera_bg_layout: BindGroupLayoutHandle,
        light_bg_layout: BindGroupLayoutHandle,
        model_bg_layout: BindGroupLayoutHandle,
        instance_bg_layout: BindGroupLayoutHandle,
        target_settings: &RenderTargetSettings,
    ) -> Self {
        let hdr_format = target_settings.hdr_format;
        let depth_format = target_settings.depth_format;
        let sample_count = target_settings.sample_count;
        let material_bg_layout = PbrMaterial::bind_group_layout(gpu, bind_groups);

        let shader_source = PbrMaterial::gbuffer_shader_source();
        let shader_module = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("pbr_gbuffer_shader"),
                source: wgpu::ShaderSource::Wgsl(shader_source.into()),
            });

        let mut crossfade_defines = BTreeSet::new();
        crossfade_defines.insert("LOD_CROSSFADE".to_string());
        let crossfade_shader_source =
            PbrMaterial::gbuffer_shader_source_with_defines(&crossfade_defines);
        let crossfade_shader_module =
            gpu.device()
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("pbr_gbuffer_shader_crossfade"),
                    source: wgpu::ShaderSource::Wgsl(crossfade_shader_source.into()),
                });

        let camera_layout = bind_groups.get_layout(camera_bg_layout).unwrap();
        let light_layout = bind_groups.get_layout(light_bg_layout).unwrap();
        let model_layout = bind_groups.get_layout(model_bg_layout).unwrap();
        let material_layout = bind_groups.get_layout(material_bg_layout).unwrap();
        let instance_layout = bind_groups.get_layout(instance_bg_layout).unwrap();

        let empty_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("empty"),
                    entries: &[],
                });

        let empty_bg = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("empty"),
            layout: &empty_layout,
            entries: &[],
        });

        let pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("pbr_gbuffer_pipeline"),
                    bind_group_layouts: &[
                        camera_layout,
                        &empty_layout,
                        model_layout,
                        material_layout,
                        instance_layout,
                    ],
                    immediate_size: 0,
                });
        let transparent_pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("pbr_transparent_pipeline"),
                    bind_group_layouts: &[
                        camera_layout,
                        light_layout,
                        model_layout,
                        material_layout,
                        instance_layout,
                    ],
                    immediate_size: 0,
                });

        // Scene-color snapshot bind group layout (group 5 of the transmissive
        // pipeline): the mip-pyramided opaque scene texture + trilinear
        // sampler + SceneColorParams uniform, all fragment-stage. This is the
        // transmissive fragment stage's only addition over the forward
        // budget: 16 sampled textures + 13 samplers total (material group is
        // 15 + 12), landing at exactly the device's 16-sampled-textures limit.
        let scene_color_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("pbr_scene_color_bgl"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                });
        let transmissive_pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("pbr_forward_transmissive_pipeline"),
                    bind_group_layouts: &[
                        camera_layout,
                        light_layout,
                        model_layout,
                        material_layout,
                        instance_layout,
                        &scene_color_bg_layout,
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

        let make_opaque =
            |label: &'static str, module: &wgpu::ShaderModule, cull_mode: Option<wgpu::Face>| {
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
                            targets: &[
                                Some(wgpu::ColorTargetState {
                                    format: wgpu::TextureFormat::Rgba8Unorm,
                                    blend: None,
                                    write_mask: wgpu::ColorWrites::ALL,
                                }),
                                Some(wgpu::ColorTargetState {
                                    format: wgpu::TextureFormat::Rgba16Float,
                                    blend: None,
                                    write_mask: wgpu::ColorWrites::ALL,
                                }),
                                Some(wgpu::ColorTargetState {
                                    format: wgpu::TextureFormat::Rg8Unorm,
                                    blend: None,
                                    write_mask: wgpu::ColorWrites::ALL,
                                }),
                                // emissive (alpha packs NDC depth for world pos reconstruction)
                                Some(wgpu::ColorTargetState {
                                    format: wgpu::TextureFormat::Rgba16Float,
                                    blend: None,
                                    write_mask: wgpu::ColorWrites::ALL,
                                }),
                            ],
                            compilation_options: Default::default(),
                        }),
                        primitive: wgpu::PrimitiveState {
                            topology: wgpu::PrimitiveTopology::TriangleList,
                            front_face: wgpu::FrontFace::Ccw,
                            cull_mode,
                            ..Default::default()
                        },
                        depth_stencil: Some(wgpu::DepthStencilState {
                            format: depth_format,
                            depth_write_enabled: true,
                            depth_compare: wgpu::CompareFunction::Less,
                            stencil: wgpu::StencilState::default(),
                            bias: wgpu::DepthBiasState::default(),
                        }),
                        multisample: wgpu::MultisampleState {
                            count: sample_count,
                            ..Default::default()
                        },
                        multiview_mask: None,
                        cache: None,
                    })
            };

        let make_transparent =
            |label: &'static str, module: &wgpu::ShaderModule, cull_mode: Option<wgpu::Face>| {
                gpu.device()
                    .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some(label),
                        layout: Some(&transparent_pipeline_layout),
                        vertex: wgpu::VertexState {
                            module,
                            entry_point: Some("vs_main"),
                            buffers: std::slice::from_ref(&vertex_layout),
                            compilation_options: Default::default(),
                        },
                        fragment: Some(wgpu::FragmentState {
                            module,
                            entry_point: Some("fs_forward_main"),
                            targets: &[Some(wgpu::ColorTargetState {
                                format: hdr_format,
                                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                                write_mask: wgpu::ColorWrites::ALL,
                            })],
                            compilation_options: Default::default(),
                        }),
                        primitive: wgpu::PrimitiveState {
                            topology: wgpu::PrimitiveTopology::TriangleList,
                            front_face: wgpu::FrontFace::Ccw,
                            cull_mode,
                            ..Default::default()
                        },
                        depth_stencil: Some(wgpu::DepthStencilState {
                            format: depth_format,
                            depth_write_enabled: false,
                            depth_compare: wgpu::CompareFunction::Less,
                            stencil: wgpu::StencilState::default(),
                            bias: wgpu::DepthBiasState::default(),
                        }),
                        multisample: wgpu::MultisampleState {
                            count: sample_count,
                            ..Default::default()
                        },
                        multiview_mask: None,
                        cache: None,
                    })
            };

        // Forward-opaque: same forward (lit) layout and `fs_forward_main` as the
        // transparent family, but opaque compositing over the deferred `hdr`
        // result: no blending, depth-test + depth-write on. The color target
        // masks alpha (`ColorWrites::COLOR`) so the deferred pass's `hdr.a` (1.0)
        // survives and the composite stays byte-consistent with pure deferred.
        // Pipeline objects still multiply only along the existing cull x
        // crossfade axes; extension lobes are uniform-flag-driven, not new
        // pipeline permutations.
        let make_forward_opaque =
            |label: &'static str, module: &wgpu::ShaderModule, cull_mode: Option<wgpu::Face>| {
                gpu.device()
                    .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some(label),
                        layout: Some(&transparent_pipeline_layout),
                        vertex: wgpu::VertexState {
                            module,
                            entry_point: Some("vs_main"),
                            buffers: std::slice::from_ref(&vertex_layout),
                            compilation_options: Default::default(),
                        },
                        fragment: Some(wgpu::FragmentState {
                            module,
                            entry_point: Some("fs_forward_main"),
                            targets: &[Some(wgpu::ColorTargetState {
                                format: hdr_format,
                                blend: None,
                                write_mask: wgpu::ColorWrites::COLOR,
                            })],
                            compilation_options: Default::default(),
                        }),
                        primitive: wgpu::PrimitiveState {
                            topology: wgpu::PrimitiveTopology::TriangleList,
                            front_face: wgpu::FrontFace::Ccw,
                            cull_mode,
                            ..Default::default()
                        },
                        depth_stencil: Some(wgpu::DepthStencilState {
                            format: depth_format,
                            depth_write_enabled: true,
                            depth_compare: wgpu::CompareFunction::Less,
                            stencil: wgpu::StencilState::default(),
                            bias: wgpu::DepthBiasState::default(),
                        }),
                        multisample: wgpu::MultisampleState {
                            count: sample_count,
                            ..Default::default()
                        },
                        multiview_mask: None,
                        cache: None,
                    })
            };

        // Forward-transmissive: the forward-opaque configuration (no blending,
        // depth-test + depth-write on, alpha masked out of the color writes)
        // with the `fs_transmissive` entry point and the 6-group layout that
        // appends the scene-color snapshot at group 5. Depth-write stays ON:
        // transmissive surfaces are opaque geometry for depth purposes (glass,
        // not alpha blending), so they must occlude later passes (transparents,
        // depth-reading post effects) exactly like forward-opaque draws.
        let make_forward_transmissive =
            |label: &'static str, module: &wgpu::ShaderModule, cull_mode: Option<wgpu::Face>| {
                gpu.device()
                    .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some(label),
                        layout: Some(&transmissive_pipeline_layout),
                        vertex: wgpu::VertexState {
                            module,
                            entry_point: Some("vs_main"),
                            buffers: std::slice::from_ref(&vertex_layout),
                            compilation_options: Default::default(),
                        },
                        fragment: Some(wgpu::FragmentState {
                            module,
                            entry_point: Some("fs_transmissive"),
                            targets: &[Some(wgpu::ColorTargetState {
                                format: hdr_format,
                                blend: None,
                                write_mask: wgpu::ColorWrites::COLOR,
                            })],
                            compilation_options: Default::default(),
                        }),
                        primitive: wgpu::PrimitiveState {
                            topology: wgpu::PrimitiveTopology::TriangleList,
                            front_face: wgpu::FrontFace::Ccw,
                            cull_mode,
                            ..Default::default()
                        },
                        depth_stencil: Some(wgpu::DepthStencilState {
                            format: depth_format,
                            depth_write_enabled: true,
                            depth_compare: wgpu::CompareFunction::Less,
                            stencil: wgpu::StencilState::default(),
                            bias: wgpu::DepthBiasState::default(),
                        }),
                        multisample: wgpu::MultisampleState {
                            count: sample_count,
                            ..Default::default()
                        },
                        multiview_mask: None,
                        cache: None,
                    })
            };

        let cull_back = Some(wgpu::Face::Back);
        let opaque_pipeline = make_opaque("pbr_gbuffer_opaque", &shader_module, cull_back);
        let opaque_pipeline_crossfade = make_opaque(
            "pbr_gbuffer_opaque_crossfade",
            &crossfade_shader_module,
            cull_back,
        );
        let opaque_pipeline_double_sided =
            make_opaque("pbr_gbuffer_opaque_double_sided", &shader_module, None);
        let opaque_pipeline_crossfade_double_sided = make_opaque(
            "pbr_gbuffer_opaque_crossfade_double_sided",
            &crossfade_shader_module,
            None,
        );
        let transparent_pipeline =
            make_transparent("pbr_forward_transparent", &shader_module, cull_back);
        let transparent_pipeline_crossfade = make_transparent(
            "pbr_forward_transparent_crossfade",
            &crossfade_shader_module,
            cull_back,
        );
        let transparent_pipeline_double_sided =
            make_transparent("pbr_forward_transparent_double_sided", &shader_module, None);
        let transparent_pipeline_crossfade_double_sided = make_transparent(
            "pbr_forward_transparent_crossfade_double_sided",
            &crossfade_shader_module,
            None,
        );
        let forward_opaque_pipeline =
            make_forward_opaque("pbr_forward_opaque", &shader_module, cull_back);
        let forward_opaque_pipeline_crossfade = make_forward_opaque(
            "pbr_forward_opaque_crossfade",
            &crossfade_shader_module,
            cull_back,
        );
        let forward_opaque_pipeline_double_sided =
            make_forward_opaque("pbr_forward_opaque_double_sided", &shader_module, None);
        let forward_opaque_pipeline_crossfade_double_sided = make_forward_opaque(
            "pbr_forward_opaque_crossfade_double_sided",
            &crossfade_shader_module,
            None,
        );
        let forward_transmissive_pipeline =
            make_forward_transmissive("pbr_forward_transmissive", &shader_module, cull_back);
        let forward_transmissive_pipeline_crossfade = make_forward_transmissive(
            "pbr_forward_transmissive_crossfade",
            &crossfade_shader_module,
            cull_back,
        );
        let forward_transmissive_pipeline_double_sided = make_forward_transmissive(
            "pbr_forward_transmissive_double_sided",
            &shader_module,
            None,
        );
        let forward_transmissive_pipeline_crossfade_double_sided = make_forward_transmissive(
            "pbr_forward_transmissive_crossfade_double_sided",
            &crossfade_shader_module,
            None,
        );

        Self {
            opaque_pipeline,
            transparent_pipeline,
            opaque_pipeline_crossfade,
            transparent_pipeline_crossfade,
            opaque_pipeline_double_sided,
            opaque_pipeline_crossfade_double_sided,
            transparent_pipeline_double_sided,
            transparent_pipeline_crossfade_double_sided,
            forward_opaque_pipeline,
            forward_opaque_pipeline_crossfade,
            forward_opaque_pipeline_double_sided,
            forward_opaque_pipeline_crossfade_double_sided,
            forward_transmissive_pipeline,
            forward_transmissive_pipeline_crossfade,
            forward_transmissive_pipeline_double_sided,
            forward_transmissive_pipeline_crossfade_double_sided,
            camera_bg_layout,
            light_bg_layout,
            model_bg_layout,
            material_bg_layout,
            instance_bg_layout,
            scene_color_bg_layout,
            empty_bg,
        }
    }

    /// Return the opaque (gbuffer) pipeline for a draw. `crossfade` selects the
    /// `LOD_CROSSFADE` shader variant; `double_sided` selects the cull-disabled
    /// variant so back faces of double-sided materials are rasterized.
    pub fn opaque_pipeline(&self, crossfade: bool, double_sided: bool) -> &wgpu::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.opaque_pipeline,
            (true, false) => &self.opaque_pipeline_crossfade,
            (false, true) => &self.opaque_pipeline_double_sided,
            (true, true) => &self.opaque_pipeline_crossfade_double_sided,
        }
    }

    /// Return the transparent (forward) pipeline. See [`Self::opaque_pipeline`]
    /// for the `crossfade` / `double_sided` flag semantics.
    pub fn transparent_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &wgpu::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.transparent_pipeline,
            (true, false) => &self.transparent_pipeline_crossfade,
            (false, true) => &self.transparent_pipeline_double_sided,
            (true, true) => &self.transparent_pipeline_crossfade_double_sided,
        }
    }

    /// Return the forward-opaque pipeline for an extension-lobe PBR draw. See
    /// [`Self::opaque_pipeline`] for the `crossfade` / `double_sided` flag
    /// semantics.
    pub fn forward_opaque_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &wgpu::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.forward_opaque_pipeline,
            (true, false) => &self.forward_opaque_pipeline_crossfade,
            (false, true) => &self.forward_opaque_pipeline_double_sided,
            (true, true) => &self.forward_opaque_pipeline_crossfade_double_sided,
        }
    }

    /// Return the forward-transmissive pipeline for a transmission-lobe PBR
    /// draw. See [`Self::opaque_pipeline`] for the `crossfade` /
    /// `double_sided` flag semantics.
    pub fn forward_transmissive_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &wgpu::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.forward_transmissive_pipeline,
            (true, false) => &self.forward_transmissive_pipeline_crossfade,
            (false, true) => &self.forward_transmissive_pipeline_double_sided,
            (true, true) => &self.forward_transmissive_pipeline_crossfade_double_sided,
        }
    }
}

/// ECS resource holding the deferred lighting fullscreen pipeline.
///
/// Four pipeline variants are compiled at construction so the runtime can
/// pick the right one based on (shadows_present, ibl_present). Each
/// variant is built with a `lighting.wgsl` preprocessed under the
/// matching combination of `HAS_SHADOWS` and `HAS_IBL` defines.
pub struct DeferredLightingPipelineRes {
    pub pipeline: wgpu::RenderPipeline,
    /// `None` when the device lacks `CUBE_ARRAY_TEXTURES` /
    /// `COMPARISON_SAMPLERS` (e.g. iOS Simulator); point-light shadows degrade
    /// to no-shadow lighting and this falls back to `pipeline`.
    pub shadow_pipeline: Option<wgpu::RenderPipeline>,
    /// Pipeline used when IBL resources are bound but no shadow atlas is
    /// present. Pipeline layout reserves empty bind-group slots at 3, 4,
    /// and 5 so group 6 stays at index 6.
    pub ibl_pipeline: wgpu::RenderPipeline,
    /// Pipeline used when both shadows and IBL are present. `None` under the
    /// same capability gate as `shadow_pipeline`; falls back to `ibl_pipeline`.
    pub shadow_ibl_pipeline: Option<wgpu::RenderPipeline>,
    pub gbuffer_bg_layout: wgpu::BindGroupLayout,
    /// `None` when shadow lighting variants are unsupported (same gate as
    /// `shadow_pipeline`). The layout declares a Comparison sampler + CubeArray
    /// texture, which fail validation on capability-limited devices.
    pub shadow_bg_layout: Option<wgpu::BindGroupLayout>,
    pub ibl_bg_layout: wgpu::BindGroupLayout,
    /// Empty bind-group layout used to fill optional slots 4 (SSAO) and
    /// 5 (volumetrics) in the IBL pipeline layouts. Stored on the
    /// resource so the corresponding `empty_bg` keeps the layout alive.
    pub empty_bg_layout: wgpu::BindGroupLayout,
    pub empty_bg: wgpu::BindGroup,
}

impl Resource for DeferredLightingPipelineRes {}

impl DeferredLightingPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        camera_bg_layout_handle: BindGroupLayoutHandle,
        light_buffer_bg_layout_handle: BindGroupLayoutHandle,
        bind_groups: &BindGroupStore,
        target_settings: &RenderTargetSettings,
    ) -> Self {
        let hdr_format = target_settings.hdr_format;
        // The `HAS_SHADOWS` lighting variants sample a `texture_depth_cube_array`
        // with a comparison sampler. On devices that lack those downlevel
        // capabilities (iOS Simulator, some low-end GPUs) the shadow shader
        // modules, bind-group layout, and pipelines all fail validation, so we
        // skip building them entirely and render point lights without shadows.
        let shadows_supported = gpu.supports_cube_array_shadows();
        let gbuffer_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("gbuffer_textures"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        // binding 3: emissive gbuffer texture (alpha packs NDC depth)
                        wgpu::BindGroupLayoutEntry {
                            binding: 3,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        // binding 4: gbuffer sampler
                        wgpu::BindGroupLayoutEntry {
                            binding: 4,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            count: None,
                        },
                    ],
                });

        let shader_source = PbrMaterial::lighting_shader_source_with_defines(&BTreeSet::new());
        let shader_module = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("deferred_lighting_shader"),
                source: wgpu::ShaderSource::Wgsl(shader_source.into()),
            });

        let mut ibl_defines = BTreeSet::new();
        ibl_defines.insert("HAS_IBL".to_string());
        let ibl_shader_source = PbrMaterial::lighting_shader_source_with_defines(&ibl_defines);
        let ibl_shader_module = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("deferred_lighting_ibl_shader"),
                source: wgpu::ShaderSource::Wgsl(ibl_shader_source.into()),
            });

        let shadow_bg_layout = if shadows_supported {
            Some(
                gpu.device()
                    .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("shadow_data"),
                        entries: &[
                            // binding 0: 2D shadow atlas (locals + fallback cascades)
                            wgpu::BindGroupLayoutEntry {
                                binding: 0,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Texture {
                                    sample_type: wgpu::TextureSampleType::Depth,
                                    view_dimension: wgpu::TextureViewDimension::D2,
                                    multisampled: false,
                                },
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 1,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Sampler(
                                    wgpu::SamplerBindingType::Comparison,
                                ),
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 2,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Uniform,
                                    has_dynamic_offset: false,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                            // binding 3: directional cascade depth array (multiview
                            // path). Bound to a 1-layer dummy on the fallback path so
                            // the single lit pipeline layout is always satisfied;
                            // `ShadowUniforms.use_cascade_array` gates its use.
                            wgpu::BindGroupLayoutEntry {
                                binding: 3,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Texture {
                                    sample_type: wgpu::TextureSampleType::Depth,
                                    view_dimension: wgpu::TextureViewDimension::D2Array,
                                    multisampled: false,
                                },
                                count: None,
                            },
                            // binding 4: point-light depth cube-array (multiview
                            // path). Bound to a 6-layer 1x1 dummy on the fallback path
                            // so the single lit pipeline layout is always satisfied;
                            // `ShadowUniforms.use_point_cube_array` gates its use.
                            wgpu::BindGroupLayoutEntry {
                                binding: 4,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Texture {
                                    sample_type: wgpu::TextureSampleType::Depth,
                                    view_dimension: wgpu::TextureViewDimension::CubeArray,
                                    multisampled: false,
                                },
                                count: None,
                            },
                            // binding 5: spot-light depth 2D-array (multiview path).
                            // Bound to a 1-layer 1x1 dummy on the fallback path so the
                            // single lit pipeline layout is always satisfied;
                            // `ShadowUniforms.use_spot_array` gates its use.
                            wgpu::BindGroupLayoutEntry {
                                binding: 5,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Texture {
                                    sample_type: wgpu::TextureSampleType::Depth,
                                    view_dimension: wgpu::TextureViewDimension::D2Array,
                                    multisampled: false,
                                },
                                count: None,
                            },
                        ],
                    }),
            )
        } else {
            None
        };

        // IBL bind group layout (group 6 in lighting.wgsl when HAS_IBL):
        //   0: prefilter cube texture (filterable Float, Cube)
        //   1: prefilter sampler (filtering)
        //   2: brdf LUT texture (filterable Float, 2D)
        //   3: brdf LUT sampler (filtering)
        //   4: IblParams uniform
        //   5: diffuse irradiance cube texture (filterable Float, Cube)
        //   6: irradiance sampler (filtering)
        let ibl_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("deferred_lighting_ibl"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::Cube,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 3,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 4,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 5,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::Cube,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 6,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            count: None,
                        },
                    ],
                });

        // Empty bind-group layout to fill optional slots 3/4/5 in the IBL
        // pipelines when they're not in use. Required because pipeline
        // layouts are positional: group 6 must sit at index 6.
        let empty_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("deferred_lighting_empty"),
                    entries: &[],
                });
        let empty_bg = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("deferred_lighting_empty_bg"),
            layout: &empty_bg_layout,
            entries: &[],
        });

        let camera_layout = bind_groups.get_layout(camera_bg_layout_handle).unwrap();
        let light_buffer_layout = bind_groups
            .get_layout(light_buffer_bg_layout_handle)
            .unwrap();

        let pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("deferred_lighting_pipeline"),
                    bind_group_layouts: &[&gbuffer_bg_layout, camera_layout, light_buffer_layout],
                    immediate_size: 0,
                });

        // No-shadow + IBL pipeline: empty layouts at groups 3, 4, 5 so the
        // IBL bind group lands at group 6 where the WGSL expects it.
        let ibl_pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("deferred_lighting_ibl_pipeline"),
                    bind_group_layouts: &[
                        &gbuffer_bg_layout,
                        camera_layout,
                        light_buffer_layout,
                        &empty_bg_layout,
                        &empty_bg_layout,
                        &empty_bg_layout,
                        &ibl_bg_layout,
                    ],
                    immediate_size: 0,
                });

        let pipeline = Self::create_pipeline(
            gpu,
            "deferred_lighting",
            &pipeline_layout,
            &shader_module,
            hdr_format,
        );
        let ibl_pipeline = Self::create_pipeline(
            gpu,
            "deferred_lighting_ibl",
            &ibl_pipeline_layout,
            &ibl_shader_module,
            hdr_format,
        );

        // The two `HAS_SHADOWS` variants (shadow + shadow_ibl) are only built
        // when the device supports cube-array shadow sampling. Their shader
        // modules, pipeline layouts (which bind `shadow_bg_layout` at group 3),
        // and pipelines all live here so capability-limited devices skip them
        // and `shadow_pipeline` / `shadow_ibl_pipeline` stay `None`.
        let (shadow_pipeline, shadow_ibl_pipeline) =
            if let Some(shadow_bg_layout) = shadow_bg_layout.as_ref() {
                let mut shadow_defines = BTreeSet::new();
                shadow_defines.insert("HAS_SHADOWS".to_string());
                let shadow_shader_source =
                    PbrMaterial::lighting_shader_source_with_defines(&shadow_defines);
                let shadow_shader_module =
                    gpu.device()
                        .create_shader_module(wgpu::ShaderModuleDescriptor {
                            label: Some("deferred_lighting_shadow_shader"),
                            source: wgpu::ShaderSource::Wgsl(shadow_shader_source.into()),
                        });

                let mut shadow_ibl_defines = BTreeSet::new();
                shadow_ibl_defines.insert("HAS_SHADOWS".to_string());
                shadow_ibl_defines.insert("HAS_IBL".to_string());
                let shadow_ibl_shader_source =
                    PbrMaterial::lighting_shader_source_with_defines(&shadow_ibl_defines);
                let shadow_ibl_shader_module =
                    gpu.device()
                        .create_shader_module(wgpu::ShaderModuleDescriptor {
                            label: Some("deferred_lighting_shadow_ibl_shader"),
                            source: wgpu::ShaderSource::Wgsl(shadow_ibl_shader_source.into()),
                        });

                let shadow_pipeline_layout =
                    gpu.device()
                        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                            label: Some("deferred_lighting_shadow_pipeline"),
                            bind_group_layouts: &[
                                &gbuffer_bg_layout,
                                camera_layout,
                                light_buffer_layout,
                                shadow_bg_layout,
                            ],
                            immediate_size: 0,
                        });

                // Shadows + IBL pipeline: shadow layout at group 3, then empty
                // at 4 and 5, then IBL at 6.
                let shadow_ibl_pipeline_layout =
                    gpu.device()
                        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                            label: Some("deferred_lighting_shadow_ibl_pipeline"),
                            bind_group_layouts: &[
                                &gbuffer_bg_layout,
                                camera_layout,
                                light_buffer_layout,
                                shadow_bg_layout,
                                &empty_bg_layout,
                                &empty_bg_layout,
                                &ibl_bg_layout,
                            ],
                            immediate_size: 0,
                        });

                let shadow_pipeline = Self::create_pipeline(
                    gpu,
                    "deferred_lighting_shadow",
                    &shadow_pipeline_layout,
                    &shadow_shader_module,
                    hdr_format,
                );
                let shadow_ibl_pipeline = Self::create_pipeline(
                    gpu,
                    "deferred_lighting_shadow_ibl",
                    &shadow_ibl_pipeline_layout,
                    &shadow_ibl_shader_module,
                    hdr_format,
                );
                (Some(shadow_pipeline), Some(shadow_ibl_pipeline))
            } else {
                (None, None)
            };

        Self {
            pipeline,
            shadow_pipeline,
            ibl_pipeline,
            shadow_ibl_pipeline,
            gbuffer_bg_layout,
            shadow_bg_layout,
            ibl_bg_layout,
            empty_bg_layout,
            empty_bg,
        }
    }

    fn create_pipeline(
        gpu: &GpuDevice,
        label: &'static str,
        layout: &wgpu::PipelineLayout,
        shader_module: &wgpu::ShaderModule,
        hdr_format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        gpu.device()
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader_module,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader_module,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: hdr_format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
    }
}

// Compile-time size assertion (must match WGSL layout: 176 bytes).
// 96-byte metallic-roughness core + a 80-byte reserved lobe block (five 16-byte
// std140 slots). Growing this in lockstep with `pbr/gbuffer.wgsl` keeps the
// deferred output byte-identical because the appended bytes are all zero.
const _: () = assert!(std::mem::size_of::<PbrMaterialUniforms>() == 176);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_white_pbr() {
        let mat = PbrMaterial::default();
        assert_eq!(mat.base_color, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(mat.metallic, 0.0);
        assert_eq!(mat.roughness, 0.5);
        assert!(mat.albedo_texture.is_none());
        assert!(mat.normal_texture.is_none());
        assert!(mat.metallic_roughness_texture.is_none());
        assert!(mat.occlusion_texture.is_none());
        assert_eq!(mat.emissive_color, [0.0, 0.0, 0.0]);
        assert!(mat.emissive_texture.is_none());
        assert!(mat.alpha_texture.is_none());
        assert_eq!(mat.normal_scale, 1.0);
        assert_eq!(mat.occlusion_strength, 1.0);
        assert_eq!(mat.emissive_strength, 1.0);
        assert_eq!(mat.alpha_mode, AlphaMode::Opaque);
        assert_eq!(mat.tiling, [1.0, 1.0]);
        assert_eq!(mat.offset, [0.0, 0.0]);
    }

    #[test]
    fn uniforms_layout_size() {
        assert_eq!(std::mem::size_of::<PbrMaterialUniforms>(), 176);
        assert_eq!(std::mem::align_of::<PbrMaterialUniforms>(), 4);
    }

    #[test]
    fn uniforms_from_default() {
        let mat = PbrMaterial::default();
        let u = mat.to_uniforms();
        assert_eq!(u.base_color, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(u.metallic, 0.0);
        assert_eq!(u.roughness, 0.5);
        assert_eq!(u.alpha_cutoff, 0.0);
        assert_eq!(u.emissive_color, [0.0, 0.0, 0.0]);
        assert_eq!(u.normal_scale, 1.0);
        assert_eq!(u.occlusion_strength, 1.0);
        assert_eq!(u.emissive_strength, 1.0);
        assert_eq!(u.tiling, [1.0, 1.0]);
        assert_eq!(u.offset, [0.0, 0.0]);
        assert_eq!(u.texture_flags, [0, 0, 0, 0]);
    }

    #[test]
    fn uniforms_carry_texture_flags() {
        let flags = crate::material::PBR_TEXTURE_BASE_COLOR
            | crate::material::PBR_TEXTURE_NORMAL
            | crate::material::PBR_TEXTURE_METALLIC_ROUGHNESS
            | crate::material::PBR_TEXTURE_OCCLUSION
            | crate::material::PBR_TEXTURE_EMISSIVE
            | crate::material::PBR_TEXTURE_ALPHA;
        let mat = PbrMaterial::default();
        let u = mat.to_uniforms_with_texture_flags(flags);
        assert_eq!(u.texture_flags, [flags, 0, 0, 0]);
    }

    #[test]
    fn uniforms_with_emissive() {
        let mat = PbrMaterial {
            emissive_color: [1.0, 0.5, 0.0],
            ..PbrMaterial::default()
        };
        let u = mat.to_uniforms();
        assert_eq!(u.emissive_color, [1.0, 0.5, 0.0]);
    }

    #[test]
    fn uniforms_alpha_cutoff_from_cutoff_mode() {
        let mat = PbrMaterial {
            alpha_mode: AlphaMode::Cutoff(0.5),
            ..PbrMaterial::default()
        };
        let u = mat.to_uniforms();
        assert_eq!(u.alpha_cutoff, 0.5);
    }

    #[test]
    fn uniforms_from_params_helper() {
        let u = PbrMaterial::uniforms_from_params([1.0, 0.0, 0.0, 1.0], 1.0, 0.2, 0.0);
        assert_eq!(u.base_color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(u.metallic, 1.0);
        assert_eq!(u.roughness, 0.2);
        assert_eq!(u.alpha_cutoff, 0.0);
    }

    #[test]
    fn gbuffer_shader_preprocesses_successfully() {
        let source = PbrMaterial::gbuffer_shader_source();
        assert!(source.contains("PbrMaterialUniforms"));
        assert!(source.contains("fn vs_main"));
        assert!(source.contains("fn fs_main"));
        assert!(source.contains("fn fs_forward_main"));
        assert!(source.contains("GBufferOutput"));
        assert!(source.contains("occlusion_texture"));
        assert!(source.contains("alpha_texture"));
    }

    #[test]
    fn lighting_shader_preprocesses_successfully() {
        let source = PbrMaterial::lighting_shader_source();
        assert!(source.contains("fn vs_main"));
        assert!(source.contains("fn fs_main"));
        assert!(source.contains("gbuffer_albedo"));
        assert!(source.contains("gbuffer_emissive"));
        assert!(source.contains("distribution_ggx"));
        assert!(source.contains("light_buffer"));
    }

    /// `HAS_IBL`-enabled lighting shader must expose the IBL bindings
    /// at group 6 that `DeferredLightingPipelineRes` reserves.
    #[test]
    fn lighting_shader_ibl_variant_contains_bindings() {
        let mut defines = BTreeSet::new();
        defines.insert("HAS_IBL".to_string());
        let source = PbrMaterial::lighting_shader_source_with_defines(&defines);
        assert!(source.contains("ibl_prefilter"));
        assert!(source.contains("ibl_brdf_lut"));
        assert!(source.contains("IblParams"));
        assert!(source.contains("@group(6)"));
        assert!(source.contains("fresnel_schlick"));
    }
}
