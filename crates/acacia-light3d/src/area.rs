use acacia_ecs::Component;
use glam::{Vec2, Vec3};
use std::f32::consts::PI;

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
}

impl RectLight {
    pub fn color(&self) -> Vec3 {
        self.color
    }

    pub fn set_color(&mut self, color: Vec3) {
        self.color = color;
    }

    #[must_use]
    pub fn with_color(mut self, color: Vec3) -> Self {
        self.color = color;
        self
    }

    pub fn intensity(&self) -> f32 {
        self.intensity
    }

    pub fn set_intensity(&mut self, intensity: f32) {
        self.intensity = intensity;
    }

    #[must_use]
    pub fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }

    pub fn size(&self) -> Vec2 {
        self.size
    }

    pub fn set_size(&mut self, size: Vec2) {
        self.size = size;
    }

    #[must_use]
    pub fn with_size(mut self, size: Vec2) -> Self {
        self.size = size;
        self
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

    pub fn set_shadow_resolution(&mut self, shadow_resolution: u32) {
        self.shadow_resolution = shadow_resolution;
    }

    #[must_use]
    pub fn with_shadow_resolution(mut self, shadow_resolution: u32) -> Self {
        self.shadow_resolution = shadow_resolution;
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
}

impl DiscLight {
    pub fn color(&self) -> Vec3 {
        self.color
    }

    pub fn set_color(&mut self, color: Vec3) {
        self.color = color;
    }

    #[must_use]
    pub fn with_color(mut self, color: Vec3) -> Self {
        self.color = color;
        self
    }

    pub fn intensity(&self) -> f32 {
        self.intensity
    }

    pub fn set_intensity(&mut self, intensity: f32) {
        self.intensity = intensity;
    }

    #[must_use]
    pub fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }

    pub fn radius(&self) -> f32 {
        self.radius
    }

    pub fn set_radius(&mut self, radius: f32) {
        self.radius = radius;
    }

    #[must_use]
    pub fn with_radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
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

    pub fn set_shadow_resolution(&mut self, shadow_resolution: u32) {
        self.shadow_resolution = shadow_resolution;
    }

    #[must_use]
    pub fn with_shadow_resolution(mut self, shadow_resolution: u32) -> Self {
        self.shadow_resolution = shadow_resolution;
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
