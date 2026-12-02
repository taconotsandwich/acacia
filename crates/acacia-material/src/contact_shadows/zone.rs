use acacia_ecs::World;
use acacia_render::CurrentRenderZones;
use acacia_zone::ZoneValue;

use super::{ContactShadowConfig, ContactShadowFeature};

/// Metre-based contact-ray parameters blended by a camera's zones.
#[derive(Clone, Copy, Debug, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.material.ContactShadows", resolve_mode = Ordered)]
pub struct ContactShadowOverride {
    #[zone_field(
        blend = Lerp,
        units = "world units",
        range = acacia_zone::ZoneRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) }
    )]
    pub length: ZoneValue<f32>,
    #[zone_field(
        blend = Lerp,
        units = "world units",
        range = acacia_zone::ZoneRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) }
    )]
    pub max_distance: ZoneValue<f32>,
    #[zone_field(
        blend = Lerp,
        units = "world units",
        range = acacia_zone::ZoneRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) }
    )]
    pub thickness: ZoneValue<f32>,
}

impl ContactShadowOverride {
    pub fn inherit(length: f32, max_distance: f32, thickness: f32) -> Self {
        Self {
            length: ZoneValue::inherit(length),
            max_distance: ZoneValue::inherit(max_distance),
            thickness: ZoneValue::inherit(thickness),
        }
    }

    fn from_base(config: ContactShadowConfig) -> Self {
        Self {
            length: ZoneValue::inherit(config.length),
            max_distance: ZoneValue::inherit(config.max_distance),
            thickness: ZoneValue::inherit(config.thickness),
        }
    }
}

impl Default for ContactShadowOverride {
    fn default() -> Self {
        Self::from_base(ContactShadowConfig::default())
    }
}

impl ContactShadowFeature {
    pub(super) fn config_for_view(&self, world: &World) -> ContactShadowConfig {
        let base = ContactShadowOverride::from_base(self.config);
        let value = world
            .get_resource::<CurrentRenderZones>()
            .map_or(base, |zones| zones.evaluate(world, base));
        ContactShadowConfig {
            length: value.length.value,
            max_distance: value.max_distance.value,
            thickness: value.thickness.value,
            ..self.config
        }
        .sanitized()
    }
}
