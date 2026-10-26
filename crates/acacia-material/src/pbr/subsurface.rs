use super::{PbrMaterial, ShadingModel};

impl PbrMaterial {
    pub(crate) fn diffusion_profile_slot(
        &self,
        profiles: Option<&crate::DiffusionProfileTable>,
    ) -> u8 {
        if self.validate_subsurface().is_err() {
            return 0;
        }
        self.diffusion_profile
            .as_ref()
            .zip(profiles)
            .map_or(0, |(profile, table)| table.slot(profile.id()))
    }

    pub(super) fn resolved_uniforms(
        &self,
        texture_flags: u32,
        profiles: Option<&crate::DiffusionProfileTable>,
    ) -> super::PbrMaterialUniforms {
        let mut uniforms = self.to_uniforms_with_texture_flags(texture_flags);
        let slot = self.diffusion_profile_slot(profiles);
        if slot != 0 {
            uniforms.texture_flags[2] = u32::from(slot);
            uniforms.subsurface_mask = self.subsurface_mask;
            uniforms.subsurface_thickness = self.subsurface_thickness;
        }
        uniforms
    }

    /// Validate the combinations the subsurface model can represent.
    pub fn validate_subsurface(&self) -> Result<(), &'static str> {
        if !self.subsurface_mask.is_finite() || !(0.0..=1.0).contains(&self.subsurface_mask) {
            return Err("subsurface mask must be finite and between 0 and 1");
        }
        if !self.subsurface_thickness.is_finite()
            || !(0.0..=1.0).contains(&self.subsurface_thickness)
        {
            return Err("subsurface thickness must be finite and between 0 and 1");
        }
        if self.diffusion_profile.is_none() {
            return Ok(());
        }
        if self.shading_model == ShadingModel::Hair {
            return Err("subsurface profiles require a Standard or Eye surface");
        }
        let mut extensions = self.lobe_flags & crate::material::MATERIAL_LOBE_FLAGS;
        if self.shading_model == ShadingModel::Eye && self.clearcoat == 0.0 {
            // Eye uses the coat texture for its iris, never as a coat lobe.
            extensions &= !crate::material::MATERIAL_FLAG_CLEARCOAT;
        }
        if self.transmission > 0.0 || extensions != 0 {
            return Err("subsurface cannot be combined with transmission or material extensions");
        }
        Ok(())
    }
}
