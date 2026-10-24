use acacia_ecs::World;
use acacia_render::CurrentRenderZones;
use acacia_zone::{ZoneOverride, ZoneParameters, ZoneValue};

use super::{ContactShadowConfig, ContactShadowFeature};

/// Metre-based contact-ray parameters blended by a camera's zones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactShadowOverride {
    pub length: ZoneValue<f32>,
    pub max_distance: ZoneValue<f32>,
    pub thickness: ZoneValue<f32>,
}

impl From<ContactShadowConfig> for ContactShadowOverride {
    fn from(config: ContactShadowConfig) -> Self {
        Self {
            length: ZoneValue::inherit(config.length),
            max_distance: ZoneValue::inherit(config.max_distance),
            thickness: ZoneValue::inherit(config.thickness),
        }
    }
}

impl Default for ContactShadowOverride {
    fn default() -> Self {
        ContactShadowConfig::default().into()
    }
}

impl ZoneOverride for ContactShadowOverride {
    const TYPE_NAME: &'static str = "acacia.material.ContactShadows";

    fn parameters(parameters: &mut ZoneParameters<Self>) {
        parameters.lerp("length", |value| &value.length, |value| &mut value.length);
        parameters.lerp(
            "max_distance",
            |value| &value.max_distance,
            |value| &mut value.max_distance,
        );
        parameters.lerp(
            "thickness",
            |value| &value.thickness,
            |value| &mut value.thickness,
        );
    }
}

impl ContactShadowFeature {
    pub(super) fn config_for_view(&self, world: &World) -> ContactShadowConfig {
        let base = ContactShadowOverride::from(self.config);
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
