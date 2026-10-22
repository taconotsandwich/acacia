//! The exposure a zone overrides for the 3D cameras it reaches.

use acacia_core::Entity;
use acacia_ecs::{GlobalTransform3D, World};
use acacia_zone::{ZoneOverride, ZoneParameters, ZoneValue, Zones};

use super::ExposureSettings;
use crate::camera3d::Camera3D;

/// The exposure a zone sets for the 3D cameras it reaches on their zone
/// layers. Each parameter it overrides blends toward the zone's value by the
/// zone's blend factor, as every zone override does; the rest keep the
/// camera's own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExposureOverride {
    /// The EV100 a Fixed camera exposes at, and an Automatic one starts from.
    pub ev100: ZoneValue<f32>,
    /// Stops added to the exposure in every mode.
    pub compensation: ZoneValue<f32>,
    /// The darkest EV100 automatic exposure goes to.
    pub min_ev100: ZoneValue<f32>,
    /// The brightest EV100 automatic exposure goes to.
    pub max_ev100: ZoneValue<f32>,
}

impl ExposureOverride {
    /// The override that sets nothing and holds `settings`' values.
    pub fn inherit(settings: &ExposureSettings) -> Self {
        Self {
            ev100: ZoneValue::inherit(settings.ev100),
            compensation: ZoneValue::inherit(settings.compensation),
            min_ev100: ZoneValue::inherit(settings.min_ev100),
            max_ev100: ZoneValue::inherit(settings.max_ev100),
        }
    }

    /// `settings` with this override's values.
    fn applied_to(&self, settings: ExposureSettings) -> ExposureSettings {
        ExposureSettings {
            ev100: self.ev100.value,
            compensation: self.compensation.value,
            min_ev100: self.min_ev100.value,
            max_ev100: self.max_ev100.value,
            ..settings
        }
    }
}

impl Default for ExposureOverride {
    fn default() -> Self {
        Self::inherit(&ExposureSettings::default())
    }
}

impl ZoneOverride for ExposureOverride {
    const TYPE_NAME: &'static str = "acacia.render3d.Exposure";

    fn parameters(parameters: &mut ZoneParameters<Self>) {
        parameters
            .lerp("ev100", |zone| &zone.ev100, |zone| &mut zone.ev100)
            .lerp(
                "compensation",
                |zone| &zone.compensation,
                |zone| &mut zone.compensation,
            )
            .lerp(
                "min_ev100",
                |zone| &zone.min_ev100,
                |zone| &mut zone.min_ev100,
            )
            .lerp(
                "max_ev100",
                |zone| &zone.max_ev100,
                |zone| &mut zone.max_ev100,
            );
    }
}

/// `settings` of the camera `entity`, with every zone on one of `layers`
/// that reaches the camera blended in. The zones are evaluated at the
/// camera's global position, where its render jobs evaluate theirs. A camera
/// without a global transform keeps `settings`.
pub(super) fn zoned(
    world: &World,
    entity: Entity,
    settings: ExposureSettings,
    layers: u32,
) -> ExposureSettings {
    let Some(position) = world
        .get_component::<GlobalTransform3D>(entity)
        .map(|transform| transform.position)
    else {
        return settings;
    };
    Zones::evaluate(
        world,
        position,
        layers,
        ExposureOverride::inherit(&settings),
    )
    .applied_to(settings)
}

/// The exposure settings in effect for `camera`, the camera `entity`, this
/// frame: its own, with the exposure overrides of the zones it is in on its
/// zone layers blended in.
pub fn camera3d_exposure_settings(
    world: &World,
    entity: Entity,
    camera: &Camera3D,
) -> ExposureSettings {
    zoned(world, entity, camera.exposure, camera.zone_layers)
}
