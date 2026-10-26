use acacia_zone::{ZoneOverride, ZoneParameters, ZoneValue};

use crate::VolumetricClouds;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CloudCoverageOverride {
    pub coverage: ZoneValue<f32>,
}

impl CloudCoverageOverride {
    pub(crate) fn inherit(base: &VolumetricClouds) -> Self {
        Self {
            coverage: ZoneValue::inherit(base.coverage),
        }
    }

    #[cfg(feature = "runtime-render")]
    fn apply(&self, base: &VolumetricClouds) -> VolumetricClouds {
        let mut resolved = base.clone();
        if self.coverage.value.is_finite() && (0.0..=1.0).contains(&self.coverage.value) {
            resolved.coverage = self.coverage.value;
        }
        resolved
    }
}

impl Default for CloudCoverageOverride {
    fn default() -> Self {
        Self::inherit(&VolumetricClouds::default())
    }
}

impl ZoneOverride for CloudCoverageOverride {
    const TYPE_NAME: &'static str = "acacia.environment.VolumetricClouds";
    fn parameters(parameters: &mut ZoneParameters<Self>) {
        parameters.lerp("coverage", |zone| &zone.coverage, |zone| &mut zone.coverage);
    }
}

#[cfg(feature = "runtime-render")]
pub(crate) fn at_point(
    world: &acacia_ecs::World,
    base: &VolumetricClouds,
    point: glam::Vec3,
    layers: u32,
) -> VolumetricClouds {
    acacia_zone::Zones::evaluate(world, point, layers, CloudCoverageOverride::inherit(base))
        .apply(base)
}

#[cfg(feature = "runtime-render")]
pub(crate) fn for_view(world: &acacia_ecs::World, base: &VolumetricClouds) -> VolumetricClouds {
    world
        .get_resource::<acacia_render::CurrentRenderZones>()
        .map_or_else(
            || base.clone(),
            |zones| {
                zones
                    .evaluate(world, CloudCoverageOverride::inherit(base))
                    .apply(base)
            },
        )
}
