use acacia_app::RenderLayerMask;
use acacia_core::{Color, TextureRef};
use acacia_ecs::Component;
use glam::{Vec2, Vec3};
use std::f32::consts::PI;

use crate::components::LightBakeMode;
use crate::engine;
use crate::error::Light3DError;
use crate::serde_texture_ref;
use crate::shadow::ShadowBias;

/// The illuminance, in lux, an area light's range ends at: past it the
/// light leaves no surface more. A default point light, 800 lm with a 20 m
/// range, leaves about 0.16 lux at its range.
pub const AREA_LIGHT_CUTOFF_LUX: f32 = 0.1;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct RectLight {
    pub(crate) color: Vec3,
    /// Luminous power in lumens, emitted from the front face.
    pub(crate) intensity: f32,
    pub(crate) use_color_temperature: bool,
    /// Black-body color temperature in kelvin (`1000..=20000`).
    pub(crate) color_temperature: f32,
    /// Width and height in metres.
    pub(crate) size: Vec2,
    pub(crate) casts_shadows: bool,
    pub(crate) contact_shadows: bool,
    pub(crate) shadow_resolution: u32,
    /// Optional per-light shadow bias overrides replacing the renderer's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) shadow_bias: Option<ShadowBias>,
    /// Render layers lit by this light (`RenderLayerMask` bits).
    pub(crate) layer_mask: u32,
    /// How this light participates in lighting bakes and runtime shading.
    pub(crate) bake_mode: LightBakeMode,
    /// Optional 2D cookie masking the emitting face.
    ///
    /// Reads unmirrored as seen from the light looking along its emitting
    /// forward axis (local `+Z`) with local `+Y` up (texture top at `+Y`,
    /// texture right at `-X`).
    #[serde(
        default,
        with = "serde_texture_ref",
        skip_serializing_if = "serde_texture_ref::is_omitted"
    )]
    pub(crate) cookie: TextureRef,
}

impl RectLight {
    /// The color, encoded in sRGB; alpha reads 1.
    pub fn color(&self) -> Color {
        Color::new(self.color.x, self.color.y, self.color.z, 1.0)
    }

    /// Set the color; its alpha is ignored. Refuses a channel outside 0 to 1.
    pub fn set_color(&mut self, color: Color) -> Result<(), Light3DError> {
        let color = engine::check_set_rect_light_color(self, color)?;
        engine::apply_set_rect_light_color(self, color);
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
        let intensity = engine::check_set_rect_light_intensity(self, intensity)?;
        engine::apply_set_rect_light_intensity(self, intensity);
        Ok(())
    }

    /// This light with the given intensity.
    pub fn with_intensity(mut self, intensity: f32) -> Result<Self, Light3DError> {
        self.set_intensity(intensity)?;
        Ok(self)
    }

    pub fn size(&self) -> Vec2 {
        self.size
    }

    /// Set the size in metres. Refuses a side that is not a finite value
    /// above 0.
    pub fn set_size(&mut self, size: Vec2) -> Result<(), Light3DError> {
        let size = engine::check_set_rect_light_size(self, size)?;
        engine::apply_set_rect_light_size(self, size);
        Ok(())
    }

    /// This light with the given size.
    pub fn with_size(mut self, size: Vec2) -> Result<Self, Light3DError> {
        self.set_size(size)?;
        Ok(self)
    }

    /// Whether this rect light casts shadows.
    ///
    /// Point, rect, and disc lights share a budget of 8 shadow-casting cubes
    /// (`MAX_POINT_SHADOWS`) allocated in packed light order (`PointLight3D`,
    /// `RectLight`, `DiscLight`). Lights past the limit stay lit without a
    /// shadow.
    pub fn casts_shadows(&self) -> bool {
        self.casts_shadows
    }

    /// Enable or disable shadows for this rect light.
    ///
    /// Point, rect, and disc lights share a budget of 8 shadow-casting cubes;
    /// lights past the limit stay lit without a shadow.
    pub fn set_casts_shadows(&mut self, casts_shadows: bool) {
        self.casts_shadows = casts_shadows;
    }

    /// This rect light with shadow casting enabled or disabled.
    ///
    /// Point, rect, and disc lights share a budget of 8 shadow-casting cubes;
    /// lights past the limit stay lit without a shadow.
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

    pub fn shadow_resolution(&self) -> u32 {
        self.shadow_resolution
    }

    /// Set the requested shadow map edge length in pixels. Refuses 0.
    pub fn set_shadow_resolution(&mut self, shadow_resolution: u32) -> Result<(), Light3DError> {
        let shadow_resolution = engine::check_set_rect_light_shadow_resolution(self, shadow_resolution)?;
        engine::apply_set_rect_light_shadow_resolution(self, shadow_resolution);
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
        let color_temperature = engine::check_set_rect_light_color_temperature(self, color_temperature)?;
        engine::apply_set_rect_light_color_temperature(self, color_temperature);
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
        let shadow_bias = engine::check_set_rect_light_shadow_bias(self, shadow_bias)?;
        engine::apply_set_rect_light_shadow_bias(self, shadow_bias);
        Ok(())
    }

    /// This light with the given shadow bias override.
    pub fn with_shadow_bias(mut self, shadow_bias: Option<ShadowBias>) -> Result<Self, Light3DError> {
        self.set_shadow_bias(shadow_bias)?;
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

    /// Cookie masking the emitting face, reading unmirrored as seen from the
    /// light looking along local `+Z` with local `+Y` up (texture top at `+Y`,
    /// texture right at `-X`).
    pub fn cookie(&self) -> TextureRef {
        self.cookie
    }

    /// Set the emitter-face cookie texture (`TextureRef::nil()` clears it).
    pub fn set_cookie(&mut self, cookie: TextureRef) {
        engine::apply_set_rect_light_cookie(self, cookie);
    }

    /// This rect light with the given emitter-face cookie texture.
    #[must_use]
    pub fn with_cookie(mut self, cookie: TextureRef) -> Self {
        self.set_cookie(cookie);
        self
    }

    /// Luminance in nits for a Lambertian emitter.
    pub fn luminance(&self) -> f32 {
        if self.size.x <= 0.0 || self.size.y <= 0.0 {
            return 0.0;
        }
        lambertian_luminance(self.intensity, self.size.x * self.size.y)
    }

    /// How far from its centre the light lights any surface with at least
    /// [`AREA_LIGHT_CUTOFF_LUX`], in metres; 0 for a light that emits
    /// nothing.
    pub fn range(&self) -> f32 {
        if self.luminance() <= 0.0 {
            return 0.0;
        }
        lambertian_range(self.intensity, 0.5 * self.size.x.hypot(self.size.y))
    }
}

impl Default for RectLight {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 800.0,
            use_color_temperature: false,
            color_temperature: 6500.0,
            size: Vec2::ONE,
            casts_shadows: true,
            contact_shadows: false,
            shadow_resolution: 1024,
            shadow_bias: None,
            layer_mask: u32::MAX,
            bake_mode: LightBakeMode::Mixed,
            cookie: TextureRef::nil(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct DiscLight {
    pub(crate) color: Vec3,
    /// Luminous power in lumens, emitted from the front face.
    pub(crate) intensity: f32,
    pub(crate) use_color_temperature: bool,
    /// Black-body color temperature in kelvin (`1000..=20000`).
    pub(crate) color_temperature: f32,
    /// Radius in metres.
    pub(crate) radius: f32,
    pub(crate) casts_shadows: bool,
    pub(crate) contact_shadows: bool,
    pub(crate) shadow_resolution: u32,
    /// Optional per-light shadow bias overrides replacing the renderer's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) shadow_bias: Option<ShadowBias>,
    /// Render layers lit by this light (`RenderLayerMask` bits).
    pub(crate) layer_mask: u32,
    /// How this light participates in lighting bakes and runtime shading.
    pub(crate) bake_mode: LightBakeMode,
}

impl DiscLight {
    /// The color, encoded in sRGB; alpha reads 1.
    pub fn color(&self) -> Color {
        Color::new(self.color.x, self.color.y, self.color.z, 1.0)
    }

    /// Set the color; its alpha is ignored. Refuses a channel outside 0 to 1.
    pub fn set_color(&mut self, color: Color) -> Result<(), Light3DError> {
        let color = engine::check_set_disc_light_color(self, color)?;
        engine::apply_set_disc_light_color(self, color);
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
        let intensity = engine::check_set_disc_light_intensity(self, intensity)?;
        engine::apply_set_disc_light_intensity(self, intensity);
        Ok(())
    }

    /// This light with the given intensity.
    pub fn with_intensity(mut self, intensity: f32) -> Result<Self, Light3DError> {
        self.set_intensity(intensity)?;
        Ok(self)
    }

    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// Set the radius in metres. Refuses anything but a finite value above 0.
    pub fn set_radius(&mut self, radius: f32) -> Result<(), Light3DError> {
        let radius = engine::check_set_disc_light_radius(self, radius)?;
        engine::apply_set_disc_light_radius(self, radius);
        Ok(())
    }

    /// This light with the given radius.
    pub fn with_radius(mut self, radius: f32) -> Result<Self, Light3DError> {
        self.set_radius(radius)?;
        Ok(self)
    }

    /// Whether this disc light casts shadows.
    ///
    /// Point, rect, and disc lights share a budget of 8 shadow-casting cubes
    /// (`MAX_POINT_SHADOWS`) allocated in packed light order (`PointLight3D`,
    /// `RectLight`, `DiscLight`). Lights past the limit stay lit without a
    /// shadow.
    pub fn casts_shadows(&self) -> bool {
        self.casts_shadows
    }

    /// Enable or disable shadows for this disc light.
    ///
    /// Point, rect, and disc lights share a budget of 8 shadow-casting cubes;
    /// lights past the limit stay lit without a shadow.
    pub fn set_casts_shadows(&mut self, casts_shadows: bool) {
        self.casts_shadows = casts_shadows;
    }

    /// This disc light with shadow casting enabled or disabled.
    ///
    /// Point, rect, and disc lights share a budget of 8 shadow-casting cubes;
    /// lights past the limit stay lit without a shadow.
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

    pub fn shadow_resolution(&self) -> u32 {
        self.shadow_resolution
    }

    /// Set the requested shadow map edge length in pixels. Refuses 0.
    pub fn set_shadow_resolution(&mut self, shadow_resolution: u32) -> Result<(), Light3DError> {
        let shadow_resolution = engine::check_set_disc_light_shadow_resolution(self, shadow_resolution)?;
        engine::apply_set_disc_light_shadow_resolution(self, shadow_resolution);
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
        let color_temperature = engine::check_set_disc_light_color_temperature(self, color_temperature)?;
        engine::apply_set_disc_light_color_temperature(self, color_temperature);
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
        let shadow_bias = engine::check_set_disc_light_shadow_bias(self, shadow_bias)?;
        engine::apply_set_disc_light_shadow_bias(self, shadow_bias);
        Ok(())
    }

    /// This light with the given shadow bias override.
    pub fn with_shadow_bias(mut self, shadow_bias: Option<ShadowBias>) -> Result<Self, Light3DError> {
        self.set_shadow_bias(shadow_bias)?;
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

    /// Luminance in nits for a Lambertian emitter.
    pub fn luminance(&self) -> f32 {
        if self.radius <= 0.0 {
            return 0.0;
        }
        lambertian_luminance(self.intensity, PI * self.radius * self.radius)
    }

    /// How far from its centre the light lights any surface with at least
    /// [`AREA_LIGHT_CUTOFF_LUX`], in metres; 0 for a light that emits
    /// nothing.
    pub fn range(&self) -> f32 {
        if self.luminance() <= 0.0 {
            return 0.0;
        }
        lambertian_range(self.intensity, self.radius)
    }
}

impl Default for DiscLight {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 800.0,
            use_color_temperature: false,
            color_temperature: 6500.0,
            radius: 0.5,
            casts_shadows: true,
            contact_shadows: false,
            shadow_resolution: 1024,
            shadow_bias: None,
            layer_mask: u32::MAX,
            bake_mode: LightBakeMode::Mixed,
        }
    }
}

fn lambertian_luminance(power: f32, area: f32) -> f32 {
    if !power.is_finite() || power < 0.0 || !area.is_finite() || area <= 0.0 {
        return 0.0;
    }
    power / (PI * area)
}

/// How far a Lambertian emitter of `power` lumens, every point of it within
/// `extent` of its centre, can light a surface with the cutoff. Each point
/// a distance `d` from the centre lies at least `d - extent` from all of
/// the emitter, and an emitter lights a surface that far away with at most
/// `power / (pi (d - extent)^2)`.
fn lambertian_range(power: f32, extent: f32) -> f32 {
    (power / (PI * AREA_LIGHT_CUTOFF_LUX)).sqrt() + extent
}
