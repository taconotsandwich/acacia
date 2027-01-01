use acacia_app::RenderLayerMask;
use acacia_core::{Color, TextureRef};

use super::{LightBakeMode, SpotLight3D};
use crate::engine;
use crate::error::Light3DError;
use crate::shadow::ShadowBias;

impl SpotLight3D {
    /// The color, encoded in sRGB; alpha reads 1.
    pub fn color(&self) -> Color {
        acacia_core::engine::color(self.color.x, self.color.y, self.color.z, 1.0)
    }

    /// Set the color; its alpha is ignored. Refuses a channel outside 0 to 1.
    pub fn set_color(&mut self, color: Color) -> Result<(), Light3DError> {
        engine::apply_set_spot_light_3d_color(self, color);
        Ok(())
    }

    /// This light with the given color.
    pub fn with_color(mut self, color: Color) -> Result<Self, Light3DError> {
        self.set_color(color)?;
        Ok(self)
    }

    pub fn intensity(&self) -> f32 {
        self.intensity
    }

    /// Set the intensity in lumens. Refuses a negative or non-finite value.
    pub fn set_intensity(&mut self, intensity: f32) -> Result<(), Light3DError> {
        let intensity = engine::check_set_spot_light_3d_intensity(self, intensity)?;
        engine::apply_set_spot_light_3d_intensity(self, intensity);
        Ok(())
    }

    /// This light with the given intensity.
    pub fn with_intensity(mut self, intensity: f32) -> Result<Self, Light3DError> {
        self.set_intensity(intensity)?;
        Ok(self)
    }

    pub fn range(&self) -> f32 {
        self.range
    }

    /// Set the range. Refuses anything but a finite value above 0.
    pub fn set_range(&mut self, range: f32) -> Result<(), Light3DError> {
        let range = engine::check_set_spot_light_3d_range(self, range)?;
        engine::apply_set_spot_light_3d_range(self, range);
        Ok(())
    }

    /// This light with the given range.
    pub fn with_range(mut self, range: f32) -> Result<Self, Light3DError> {
        self.set_range(range)?;
        Ok(self)
    }

    /// The half-angle from the light's axis of the cone of full intensity, in
    /// radians.
    pub fn inner_angle(&self) -> f32 {
        self.inner_angle
    }

    /// Set the inner cone's half-angle from the light's axis, in radians.
    /// Refuses a value outside 0 to PI/2, or above the outer angle.
    pub fn set_inner_angle(&mut self, inner_angle: f32) -> Result<(), Light3DError> {
        let inner_angle = engine::check_set_spot_light_3d_inner_angle(self, inner_angle)?;
        engine::apply_set_spot_light_3d_inner_angle(self, inner_angle);
        Ok(())
    }

    /// This light with the given inner half-angle.
    pub fn with_inner_angle(mut self, inner_angle: f32) -> Result<Self, Light3DError> {
        self.set_inner_angle(inner_angle)?;
        Ok(self)
    }

    /// The half-angle from the light's axis at which the light fades to zero,
    /// in radians.
    pub fn outer_angle(&self) -> f32 {
        self.outer_angle
    }

    /// Set the outer cone's half-angle from the light's axis, in radians.
    /// Refuses a value outside 0 to PI/2, or below the inner angle.
    pub fn set_outer_angle(&mut self, outer_angle: f32) -> Result<(), Light3DError> {
        let outer_angle = engine::check_set_spot_light_3d_outer_angle(self, outer_angle)?;
        engine::apply_set_spot_light_3d_outer_angle(self, outer_angle);
        Ok(())
    }

    /// This light with the given outer half-angle.
    pub fn with_outer_angle(mut self, outer_angle: f32) -> Result<Self, Light3DError> {
        self.set_outer_angle(outer_angle)?;
        Ok(self)
    }

    /// Whether this spot light casts shadows.
    ///
    /// Up to 16 spot lights (`MAX_SPOT_SHADOWS`) cast shadows simultaneously
    /// into `shadow_spot_array`. Spot lights past the limit stay lit without
    /// a shadow.
    pub fn casts_shadows(&self) -> bool {
        self.casts_shadows
    }

    /// Enable or disable shadows for this spot light.
    ///
    /// Up to 16 spot lights cast shadows simultaneously; spot lights past the
    /// limit stay lit without a shadow.
    pub fn set_casts_shadows(&mut self, casts_shadows: bool) {
        self.casts_shadows = casts_shadows;
    }

    /// This spot light with shadow casting enabled or disabled.
    ///
    /// Up to 16 spot lights cast shadows simultaneously; spot lights past the
    /// limit stay lit without a shadow.
    #[must_use]
    pub fn with_casts_shadows(mut self, casts_shadows: bool) -> Self {
        self.casts_shadows = casts_shadows;
        self
    }

    pub fn contact_shadows(&self) -> bool {
        self.contact_shadows
    }

    pub fn set_contact_shadows(&mut self, contact_shadows: bool) {
        self.contact_shadows = contact_shadows;
    }

    #[must_use]
    pub fn with_contact_shadows(mut self, contact_shadows: bool) -> Self {
        self.contact_shadows = contact_shadows;
        self
    }

    pub fn source_radius(&self) -> f32 {
        self.source_radius
    }

    /// Set the emitter radius in metres. Refuses a negative or non-finite value.
    pub fn set_source_radius(&mut self, source_radius: f32) -> Result<(), Light3DError> {
        let source_radius = engine::check_set_spot_light_3d_source_radius(self, source_radius)?;
        engine::apply_set_spot_light_3d_source_radius(self, source_radius);
        Ok(())
    }

    /// This light with the given emitter radius.
    pub fn with_source_radius(mut self, source_radius: f32) -> Result<Self, Light3DError> {
        self.set_source_radius(source_radius)?;
        Ok(self)
    }

    pub fn shadow_resolution(&self) -> u32 {
        self.shadow_resolution
    }

    /// Set the requested shadow map edge length in pixels. Refuses 0.
    pub fn set_shadow_resolution(&mut self, shadow_resolution: u32) -> Result<(), Light3DError> {
        let shadow_resolution = engine::check_set_spot_light_3d_shadow_resolution(self, shadow_resolution)?;
        engine::apply_set_spot_light_3d_shadow_resolution(self, shadow_resolution);
        Ok(())
    }

    /// This light with the given shadow map edge length.
    pub fn with_shadow_resolution(mut self, shadow_resolution: u32) -> Result<Self, Light3DError> {
        self.set_shadow_resolution(shadow_resolution)?;
        Ok(self)
    }

    pub fn use_color_temperature(&self) -> bool {
        self.use_color_temperature
    }

    pub fn set_use_color_temperature(&mut self, use_color_temperature: bool) {
        self.use_color_temperature = use_color_temperature;
    }

    #[must_use]
    pub fn with_use_color_temperature(mut self, use_color_temperature: bool) -> Self {
        self.use_color_temperature = use_color_temperature;
        self
    }

    pub fn color_temperature(&self) -> f32 {
        self.color_temperature
    }

    /// Set the black-body color temperature in kelvin. Refuses a value outside 1000 to 20000.
    pub fn set_color_temperature(&mut self, color_temperature: f32) -> Result<(), Light3DError> {
        let color_temperature = engine::check_set_spot_light_3d_color_temperature(self, color_temperature)?;
        engine::apply_set_spot_light_3d_color_temperature(self, color_temperature);
        Ok(())
    }

    /// This light with the given color temperature.
    pub fn with_color_temperature(mut self, color_temperature: f32) -> Result<Self, Light3DError> {
        self.set_color_temperature(color_temperature)?;
        Ok(self)
    }

    pub fn shadow_bias(&self) -> Option<ShadowBias> {
        self.shadow_bias
    }

    /// Set optional per-light shadow bias overrides. Refuses negative or non-finite values.
    pub fn set_shadow_bias(&mut self, shadow_bias: Option<ShadowBias>) -> Result<(), Light3DError> {
        let shadow_bias = engine::check_set_spot_light_3d_shadow_bias(self, shadow_bias)?;
        engine::apply_set_spot_light_3d_shadow_bias(self, shadow_bias);
        Ok(())
    }

    /// This light with the given shadow bias override.
    pub fn with_shadow_bias(mut self, shadow_bias: Option<ShadowBias>) -> Result<Self, Light3DError> {
        self.set_shadow_bias(shadow_bias)?;
        Ok(self)
    }

    pub fn volumetric_intensity(&self) -> f32 {
        self.volumetric_intensity
    }

    /// Set the volumetric fog scattering multiplier. Refuses negative or non-finite values.
    pub fn set_volumetric_intensity(&mut self, volumetric_intensity: f32) -> Result<(), Light3DError> {
        let volumetric_intensity = engine::check_set_spot_light_3d_volumetric_intensity(self, volumetric_intensity)?;
        engine::apply_set_spot_light_3d_volumetric_intensity(self, volumetric_intensity);
        Ok(())
    }

    /// This light with the given volumetric fog scattering multiplier.
    pub fn with_volumetric_intensity(mut self, volumetric_intensity: f32) -> Result<Self, Light3DError> {
        self.set_volumetric_intensity(volumetric_intensity)?;
        Ok(self)
    }

    /// Render layers lit by this light.
    pub fn layer_mask(&self) -> RenderLayerMask {
        RenderLayerMask::new(self.layer_mask)
    }

    /// Set the render layers lit by this light.
    pub fn set_layer_mask(&mut self, layer_mask: RenderLayerMask) {
        self.layer_mask = layer_mask.value();
    }

    /// This light with the given render layers.
    #[must_use]
    pub fn with_layer_mask(mut self, layer_mask: RenderLayerMask) -> Self {
        self.layer_mask = layer_mask.value();
        self
    }

    /// How this light participates in lighting bakes and runtime shading.
    pub fn bake_mode(&self) -> LightBakeMode {
        self.bake_mode
    }

    /// This light with the given bake mode.
    #[must_use]
    pub fn with_bake_mode(mut self, bake_mode: LightBakeMode) -> Self {
        self.bake_mode = bake_mode;
        self
    }

    /// Cookie projected across the spot cone, reading unmirrored as seen from
    /// the light looking along local `+Z` with local `+Y` up (texture top at
    /// `+Y`, texture right at `-X`).
    pub fn cookie(&self) -> TextureRef {
        self.cookie
    }

    /// Set the spot cone cookie texture (`TextureRef::nil()` clears it).
    pub fn set_cookie(&mut self, cookie: TextureRef) {
        engine::apply_set_spot_light_3d_cookie(self, cookie);
    }

    /// This spot light with the given cone cookie texture.
    #[must_use]
    pub fn with_cookie(mut self, cookie: TextureRef) -> Self {
        self.set_cookie(cookie);
        self
    }

    pub fn ies_profile(&self) -> TextureRef {
        self.ies_profile
    }

    pub fn set_ies_profile(&mut self, ies_profile: TextureRef) {
        engine::apply_set_spot_light_3d_ies_profile(self, ies_profile);
    }

    #[must_use]
    pub fn with_ies_profile(mut self, ies_profile: TextureRef) -> Self {
        self.set_ies_profile(ies_profile);
        self
    }
}
