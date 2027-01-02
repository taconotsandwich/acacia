use acacia_core::SettingOverride;
use acacia_ecs::World;
use acacia_render::CurrentRenderZones;

use super::{AcaciaContactShadowFeature, ContactShadowConfig};

/// Metre-based contact-ray parameters blended by a camera's zones.
#[derive(Clone, Copy, Debug, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.material.ContactShadow", resolve_mode = Ordered)]
#[non_exhaustive]
pub struct ContactShadowOverride {
    #[zone_field(
        blend = Lerp,
        units = "world units",
        range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) }
    )]
    pub length: SettingOverride<f32>,
    #[zone_field(
        blend = Lerp,
        units = "world units",
        range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) }
    )]
    pub max_distance: SettingOverride<f32>,
    #[zone_field(
        blend = Lerp,
        units = "world units",
        range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) }
    )]
    pub thickness: SettingOverride<f32>,
}

impl ContactShadowOverride {
    fn from_base(config: ContactShadowConfig) -> Self {
        Self {
            length: SettingOverride::inherit(config.length),
            max_distance: SettingOverride::inherit(config.max_distance),
            thickness: SettingOverride::inherit(config.thickness),
        }
    }

    /// This override with `length` set.
    #[must_use]
    pub fn with_length(mut self, length: SettingOverride<f32>) -> Self {
        self.length = length;
        self
    }

    /// This override with `max_distance` set.
    #[must_use]
    pub fn with_max_distance(mut self, max_distance: SettingOverride<f32>) -> Self {
        self.max_distance = max_distance;
        self
    }

    /// This override with `thickness` set.
    #[must_use]
    pub fn with_thickness(mut self, thickness: SettingOverride<f32>) -> Self {
        self.thickness = thickness;
        self
    }
}

impl Default for ContactShadowOverride {
    fn default() -> Self {
        Self::from_base(ContactShadowConfig::default())
    }
}

impl AcaciaContactShadowFeature {
    pub(super) fn config_for_view(&self, world: &World) -> ContactShadowConfig {
        let base = ContactShadowOverride::from_base(self.config);
        let binding = world
            .get_resource::<crate::zone_overrides::MaterialZoneBindings>()
            .map(|bindings| bindings.contact_shadows.clone())
            .or_else(|| {
                world
                    .get_resource::<acacia_zone::ZoneOverrideRegistry>()
                    .and_then(|registry| registry.register().ok())
            });
        let value = match (CurrentRenderZones::current(world), binding) {
            (Some(zones), Some(binding)) => zones.evaluate(&binding, base, None).unwrap_or_else(|error| {
                tracing::warn!("contact shadow zone evaluation failed: {error}");
                base
            }),
            _ => base,
        };
        ContactShadowConfig {
            length: value.length.value,
            max_distance: value.max_distance.value,
            thickness: value.thickness.value,
            ..self.config
        }
        .sanitized()
    }
}
