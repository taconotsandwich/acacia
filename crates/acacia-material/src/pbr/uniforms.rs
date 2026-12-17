use super::*;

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
    // the lobe passes (clearcoat, sheen, transmission/volume, specular,
    // anisotropy) consume; the G-buffer pass reads the one extension its
    // slab holds. The lobe shader branches that consume them are gated on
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
    // slot 11 (bytes 176..192): the shading model, then the strands only a
    // Hair surface reads.
    pub shading_model: u32,
    pub hair_specular: f32,
    pub hair_shift: f32,
    pub hair_scatter: f32,
    // slot 12 (bytes 192..208): the cornea and iris only an Eye surface
    // reads.
    pub cornea_ior: f32,
    pub iris_depth: f32,
    pub subsurface_mask: f32,
    pub subsurface_thickness: f32,
}

impl PbrMaterial {
    /// Build the GPU uniforms from this material's CPU-side data.
    #[doc(hidden)]
    pub fn to_uniforms(&self) -> PbrMaterialUniforms {
        self.to_uniforms_with_texture_flags(0)
    }

    #[doc(hidden)]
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
        // A Hair or Eye surface runs no extension lobe branch.
        let lobe_flags = match self.shading_model {
            ShadingModel::Standard => self.lobe_flags & crate::material::MATERIAL_LOBE_FLAGS,
            ShadingModel::Hair | ShadingModel::Eye => 0,
        };
        let material_flags = double_sided_flag | lobe_flags;
        PbrMaterialUniforms {
            base_color: [
                self.base_color.r,
                self.base_color.g,
                self.base_color.b,
                self.base_color.a,
            ],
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
            // never change the shading of materials without those lobes. The
            // IOR alone sets the base F0 of every surface.
            specular_color: self.specular_color,
            specular_factor: self.specular,
            attenuation_color: self.attenuation_color,
            attenuation_distance: self.attenuation_distance,
            transmission_factor: self.transmission,
            thickness: self.thickness,
            ior: self.ior,
            _lobe_pad: 0.0,
            shading_model: self.shading_model as u32,
            hair_specular: self.hair_specular,
            hair_shift: self.hair_shift,
            hair_scatter: self.hair_scatter,
            cornea_ior: self.cornea_ior,
            iris_depth: self.iris_depth,
            subsurface_mask: 0.0,
            subsurface_thickness: 0.0,
        }
    }

    /// Build uniforms from raw parameters (used by engine when no full material is available).
    pub(crate) fn uniforms_from_params(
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
            shading_model: ShadingModel::Standard as u32,
            hair_specular: 0.0,
            hair_shift: 0.0,
            hair_scatter: 0.0,
            cornea_ior: 0.0,
            iris_depth: 0.0,
            subsurface_mask: 0.0,
            subsurface_thickness: 0.0,
        }
    }
}
