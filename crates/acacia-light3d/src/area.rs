use acacia_ecs::Component;
use glam::{Vec2, Vec3};
use std::f32::consts::PI;

/// The illuminance, in lux, an area light's range ends at: past it the
/// light leaves no surface more. A default point light, 800 lm with a 20 m
/// range, leaves about 0.16 lux at its range.
pub const AREA_LIGHT_CUTOFF_LUX: f32 = 0.1;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[component(enableable)]
pub struct RectLight {
    pub color: Vec3,
    /// Luminous power in lumens, emitted from the front face.
    pub intensity: f32,
    /// Width and height in metres.
    pub size: Vec2,
    pub casts_shadows: bool,
    pub contact_shadows: bool,
    pub shadow_resolution: u32,
}

impl RectLight {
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
#[component(enableable)]
pub struct DiscLight {
    pub color: Vec3,
    /// Luminous power in lumens, emitted from the front face.
    pub intensity: f32,
    /// Radius in metres.
    pub radius: f32,
    pub casts_shadows: bool,
    pub contact_shadows: bool,
    pub shadow_resolution: u32,
}

impl DiscLight {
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
