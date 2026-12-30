use acacia_app::RenderLayerMask;
use acacia_core::Color;
use acacia_ecs::Component;
use glam::{Vec2, Vec3};
use std::f32::consts::PI;

use crate::engine;
use crate::error::Light3DError;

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
    /// Width and height in metres.
    pub(crate) size: Vec2,
    pub(crate) casts_shadows: bool,
    pub(crate) contact_shadows: bool,
    pub(crate) shadow_resolution: u32,
    /// Render layers lit by this light (`RenderLayerMask` bits).
    pub(crate) layer_mask: u32,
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

    pub fn casts_shadows(&self) -> bool {
        self.casts_shadows
    }

    pub fn set_casts_shadows(&mut self, casts_shadows: bool) {
        self.casts_shadows = casts_shadows;
    }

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
            size: Vec2::ONE,
            casts_shadows: true,
            contact_shadows: false,
            shadow_resolution: 1024,
            layer_mask: u32::MAX,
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
    /// Radius in metres.
    pub(crate) radius: f32,
    pub(crate) casts_shadows: bool,
    pub(crate) contact_shadows: bool,
    pub(crate) shadow_resolution: u32,
    /// Render layers lit by this light (`RenderLayerMask` bits).
    pub(crate) layer_mask: u32,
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

    pub fn casts_shadows(&self) -> bool {
        self.casts_shadows
    }

    pub fn set_casts_shadows(&mut self, casts_shadows: bool) {
        self.casts_shadows = casts_shadows;
    }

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
            radius: 0.5,
            casts_shadows: true,
            contact_shadows: false,
            shadow_resolution: 1024,
            layer_mask: u32::MAX,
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
