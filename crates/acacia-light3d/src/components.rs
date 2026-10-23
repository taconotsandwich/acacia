use acacia_ecs::Component;
use glam::Vec3;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AtmosphereLight {
    #[default]
    None,
    Primary,
    Secondary,
}

/// Directional light component. Represents an infinitely distant light source
/// with parallel rays (e.g., sunlight).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[component(enableable)]
pub struct DirectionalLight3D {
    #[serde(default)]
    pub atmosphere_light: AtmosphereLight,
    pub color: Vec3,
    /// Illuminance in lux.
    pub intensity: f32,
    pub casts_shadows: bool,
    pub contact_shadows: bool,
    /// Apparent source diameter in degrees.
    pub angular_diameter: f32,
    /// Requested shadow map edge length in pixels, within the renderer budget.
    pub shadow_resolution: u32,
}

impl Default for DirectionalLight3D {
    fn default() -> Self {
        Self {
            atmosphere_light: AtmosphereLight::None,
            color: Vec3::ONE,
            intensity: 100_000.0,
            casts_shadows: true,
            contact_shadows: false,
            angular_diameter: 0.53,
            shadow_resolution: 1024,
        }
    }
}

/// Point light component. Emits light in all directions from a single point.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[component(enableable)]
pub struct PointLight3D {
    pub color: Vec3,
    /// Luminous power in lumens.
    pub intensity: f32,
    /// Attenuation cutoff distance.
    pub range: f32,
    pub casts_shadows: bool,
    pub contact_shadows: bool,
    /// Physical emitter radius in metres.
    pub source_radius: f32,
    /// Requested shadow map edge length in pixels, within the renderer budget.
    pub shadow_resolution: u32,
}

impl Default for PointLight3D {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 800.0,
            range: 20.0,
            casts_shadows: true,
            contact_shadows: false,
            source_radius: 0.0,
            shadow_resolution: 1024,
        }
    }
}

/// Spot light component. Emits light in a cone from a single point.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[component(enableable)]
pub struct SpotLight3D {
    pub color: Vec3,
    /// Luminous power in lumens.
    pub intensity: f32,
    /// Attenuation cutoff distance.
    pub range: f32,
    /// Inner cone angle in radians (full intensity within this cone).
    pub inner_angle: f32,
    /// Outer cone angle in radians (light fades to zero at this cone).
    pub outer_angle: f32,
    pub casts_shadows: bool,
    pub contact_shadows: bool,
    /// Physical emitter radius in metres.
    pub source_radius: f32,
    /// Requested shadow map edge length in pixels, within the renderer budget.
    pub shadow_resolution: u32,
}

impl Default for SpotLight3D {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 800.0,
            range: 30.0,
            inner_angle: 0.3491,
            outer_angle: std::f32::consts::FRAC_PI_6,
            casts_shadows: true,
            contact_shadows: false,
            source_radius: 0.0,
            shadow_resolution: 1024,
        }
    }
}

#[cfg(test)]
#[path = "tests/components/mod.rs"]
mod tests;
