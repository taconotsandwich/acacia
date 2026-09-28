use acacia_ecs::Component;
use glam::Vec3;

/// Directional light component. Represents an infinitely distant light source
/// with parallel rays (e.g., sunlight).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DirectionalLight3D {
    pub color: Vec3,
    /// Illuminance in lux.
    pub intensity: f32,
}

impl Component for DirectionalLight3D {
    fn name() -> &'static str {
        "DirectionalLight3D"
    }
}

impl Default for DirectionalLight3D {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 100_000.0,
        }
    }
}

/// Marker component indicating an entity casts shadows.
#[derive(Component)]
pub struct ShadowCaster3D;

/// Point light component. Emits light in all directions from a single point.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PointLight3D {
    pub color: Vec3,
    /// Luminous power in lumens.
    pub intensity: f32,
    /// Attenuation cutoff distance.
    pub range: f32,
}

impl Component for PointLight3D {
    fn name() -> &'static str {
        "PointLight3D"
    }
}

impl Default for PointLight3D {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 800.0,
            range: 20.0,
        }
    }
}

/// Spot light component. Emits light in a cone from a single point.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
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
}

impl Component for SpotLight3D {
    fn name() -> &'static str {
        "SpotLight3D"
    }
}

impl Default for SpotLight3D {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 800.0,
            range: 30.0,
            inner_angle: 0.3491,
            outer_angle: std::f32::consts::FRAC_PI_6,
        }
    }
}

#[cfg(test)]
#[path = "tests/components/mod.rs"]
mod tests;

impl acacia_ecs::EnableableComponent for DirectionalLight3D {}

impl acacia_ecs::EnableableComponent for PointLight3D {}

impl acacia_ecs::EnableableComponent for SpotLight3D {}
