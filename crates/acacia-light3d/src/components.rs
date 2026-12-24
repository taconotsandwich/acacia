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
#[serde(default)]
#[component(enableable)]
pub struct DirectionalLight3D {
    pub(crate) atmosphere_light: AtmosphereLight,
    pub(crate) color: Vec3,
    /// Illuminance in lux.
    pub(crate) intensity: f32,
    pub(crate) casts_shadows: bool,
    pub(crate) contact_shadows: bool,
    /// Apparent source diameter in degrees.
    pub(crate) angular_diameter: f32,
    /// Requested shadow map edge length in pixels, within the renderer budget.
    pub(crate) shadow_resolution: u32,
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

impl DirectionalLight3D {
    pub fn atmosphere_light(&self) -> AtmosphereLight {
        self.atmosphere_light
    }

    pub fn set_atmosphere_light(&mut self, atmosphere_light: AtmosphereLight) {
        self.atmosphere_light = atmosphere_light;
    }

    #[must_use]
    pub fn with_atmosphere_light(mut self, atmosphere_light: AtmosphereLight) -> Self {
        self.atmosphere_light = atmosphere_light;
        self
    }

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

    pub fn angular_diameter(&self) -> f32 {
        self.angular_diameter
    }

    pub fn set_angular_diameter(&mut self, angular_diameter: f32) {
        self.angular_diameter = angular_diameter;
    }

    #[must_use]
    pub fn with_angular_diameter(mut self, angular_diameter: f32) -> Self {
        self.angular_diameter = angular_diameter;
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
}

/// Point light component. Emits light in all directions from a single point.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct PointLight3D {
    pub(crate) color: Vec3,
    /// Luminous power in lumens.
    pub(crate) intensity: f32,
    /// Attenuation cutoff distance.
    pub(crate) range: f32,
    pub(crate) casts_shadows: bool,
    pub(crate) contact_shadows: bool,
    /// Physical emitter radius in metres.
    pub(crate) source_radius: f32,
    /// Requested shadow map edge length in pixels, within the renderer budget.
    pub(crate) shadow_resolution: u32,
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

impl PointLight3D {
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

    pub fn range(&self) -> f32 {
        self.range
    }

    pub fn set_range(&mut self, range: f32) {
        self.range = range;
    }

    #[must_use]
    pub fn with_range(mut self, range: f32) -> Self {
        self.range = range;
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

    pub fn source_radius(&self) -> f32 {
        self.source_radius
    }

    pub fn set_source_radius(&mut self, source_radius: f32) {
        self.source_radius = source_radius;
    }

    #[must_use]
    pub fn with_source_radius(mut self, source_radius: f32) -> Self {
        self.source_radius = source_radius;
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
}

/// Spot light component. Emits light in a cone from a single point.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct SpotLight {
    pub(crate) color: Vec3,
    /// Luminous power in lumens.
    pub(crate) intensity: f32,
    /// Attenuation cutoff distance.
    pub(crate) range: f32,
    /// Inner cone angle in radians (full intensity within this cone).
    pub(crate) inner_angle: f32,
    /// Outer cone angle in radians (light fades to zero at this cone).
    pub(crate) outer_angle: f32,
    pub(crate) casts_shadows: bool,
    pub(crate) contact_shadows: bool,
    /// Physical emitter radius in metres.
    pub(crate) source_radius: f32,
    /// Requested shadow map edge length in pixels, within the renderer budget.
    pub(crate) shadow_resolution: u32,
}

impl Default for SpotLight {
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

impl SpotLight {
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

    pub fn range(&self) -> f32 {
        self.range
    }

    pub fn set_range(&mut self, range: f32) {
        self.range = range;
    }

    #[must_use]
    pub fn with_range(mut self, range: f32) -> Self {
        self.range = range;
        self
    }

    pub fn inner_angle(&self) -> f32 {
        self.inner_angle
    }

    pub fn set_inner_angle(&mut self, inner_angle: f32) {
        self.inner_angle = inner_angle;
    }

    #[must_use]
    pub fn with_inner_angle(mut self, inner_angle: f32) -> Self {
        self.inner_angle = inner_angle;
        self
    }

    pub fn outer_angle(&self) -> f32 {
        self.outer_angle
    }

    pub fn set_outer_angle(&mut self, outer_angle: f32) {
        self.outer_angle = outer_angle;
    }

    #[must_use]
    pub fn with_outer_angle(mut self, outer_angle: f32) -> Self {
        self.outer_angle = outer_angle;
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

    pub fn source_radius(&self) -> f32 {
        self.source_radius
    }

    pub fn set_source_radius(&mut self, source_radius: f32) {
        self.source_radius = source_radius;
    }

    #[must_use]
    pub fn with_source_radius(mut self, source_radius: f32) -> Self {
        self.source_radius = source_radius;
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
}

#[cfg(test)]
#[path = "tests/components/mod.rs"]
mod tests;
