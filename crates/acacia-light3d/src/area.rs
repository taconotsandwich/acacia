use acacia_ecs::Component;
use glam::{Vec2, Vec3};
use std::f32::consts::PI;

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
