use acacia_ecs::Component;
use glam::Vec3;

/// Directional light component. Represents an infinitely distant light source
/// with parallel rays (e.g., sunlight).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DirectionalLight3D {
    pub color: Vec3,
    /// Illuminance in lux.
    pub intensity: f32,
    pub enabled: bool,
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
            enabled: true,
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
    pub enabled: bool,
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
            enabled: true,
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
    pub enabled: bool,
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
            enabled: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directional_light_defaults() {
        let light = DirectionalLight3D::default();
        assert_eq!(light.color, Vec3::ONE);
        assert_eq!(light.intensity, 100_000.0);
        assert!(light.enabled);
    }

    #[test]
    fn directional_light_component_name() {
        assert_eq!(DirectionalLight3D::name(), "DirectionalLight3D");
    }

    #[test]
    fn shadow_caster_3d_component_name() {
        assert_eq!(ShadowCaster3D::name(), "ShadowCaster3D");
    }

    #[test]
    fn directional_light_custom_values() {
        let light = DirectionalLight3D {
            color: Vec3::new(1.0, 0.9, 0.8),
            intensity: 2.5,
            enabled: false,
        };
        assert_eq!(light.color, Vec3::new(1.0, 0.9, 0.8));
        assert_eq!(light.intensity, 2.5);
        assert!(!light.enabled);
    }

    #[test]
    fn directional_light_clone_eq() {
        let light = DirectionalLight3D::default();
        let cloned = light.clone();
        assert_eq!(light, cloned);
    }

    #[test]
    fn shadow_caster_3d_is_zero_sized() {
        assert_eq!(std::mem::size_of::<ShadowCaster3D>(), 0);
    }

    #[test]
    fn point_light_defaults() {
        let light = PointLight3D::default();
        assert_eq!(light.color, Vec3::ONE);
        assert_eq!(light.intensity, 800.0);
        assert_eq!(light.range, 20.0);
        assert!(light.enabled);
    }

    #[test]
    fn point_light_component_name() {
        assert_eq!(PointLight3D::name(), "PointLight3D");
    }

    #[test]
    fn point_light_custom_values() {
        let light = PointLight3D {
            color: Vec3::new(1.0, 0.5, 0.0),
            intensity: 1600.0,
            range: 50.0,
            enabled: false,
        };
        assert_eq!(light.color, Vec3::new(1.0, 0.5, 0.0));
        assert_eq!(light.intensity, 1600.0);
        assert_eq!(light.range, 50.0);
        assert!(!light.enabled);
    }

    #[test]
    fn point_light_clone_eq() {
        let light = PointLight3D::default();
        let cloned = light.clone();
        assert_eq!(light, cloned);
    }

    #[test]
    fn spot_light_defaults() {
        let light = SpotLight3D::default();
        assert_eq!(light.color, Vec3::ONE);
        assert_eq!(light.intensity, 800.0);
        assert_eq!(light.range, 30.0);
        assert_eq!(light.inner_angle, 0.3491);
        assert_eq!(light.outer_angle, std::f32::consts::FRAC_PI_6);
        assert!(light.enabled);
    }

    #[test]
    fn spot_light_component_name() {
        assert_eq!(SpotLight3D::name(), "SpotLight3D");
    }

    #[test]
    fn spot_light_custom_values() {
        let light = SpotLight3D {
            color: Vec3::new(0.8, 0.8, 1.0),
            intensity: 400.0,
            range: 10.0,
            inner_angle: 0.2,
            outer_angle: 0.5,
            enabled: false,
        };
        assert_eq!(light.color, Vec3::new(0.8, 0.8, 1.0));
        assert_eq!(light.intensity, 400.0);
        assert_eq!(light.range, 10.0);
        assert_eq!(light.inner_angle, 0.2);
        assert_eq!(light.outer_angle, 0.5);
        assert!(!light.enabled);
    }

    #[test]
    fn spot_light_clone_eq() {
        let light = SpotLight3D::default();
        let cloned = light.clone();
        assert_eq!(light, cloned);
    }
}
