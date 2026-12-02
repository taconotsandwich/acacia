use acacia_zone::ZoneValue;

use crate::VolumetricClouds;

#[derive(Clone, Debug, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.environment.VolumetricClouds", resolve_mode = Ordered)]
pub struct CloudCoverageOverride {
    #[zone_field(blend = Lerp, range = acacia_zone::ZoneRange { min: Some(0.0), max: Some(1.0) })]
    pub coverage: ZoneValue<f32>,
}

impl CloudCoverageOverride {
    pub fn inherit(coverage: f32) -> Self {
        Self {
            coverage: ZoneValue::inherit(coverage),
        }
    }
    fn from_base(base: &VolumetricClouds) -> Self {
        Self {
            coverage: ZoneValue::inherit(base.coverage),
        }
    }

    #[cfg(feature = "runtime-render")]
    pub(crate) fn apply(&self, base: &VolumetricClouds) -> VolumetricClouds {
        let mut resolved = base.clone();
        if self.coverage.value.is_finite() && (0.0..=1.0).contains(&self.coverage.value) {
            resolved.coverage = self.coverage.value;
        }
        resolved
    }
}

impl Default for CloudCoverageOverride {
    fn default() -> Self {
        Self::from_base(&VolumetricClouds::default())
    }
}

#[cfg(feature = "runtime-render")]
pub(crate) fn at_point(
    world: &acacia_ecs::World,
    base: &VolumetricClouds,
    point: glam::Vec3,
    layers: u32,
) -> VolumetricClouds {
    acacia_zone::Zones::evaluate(world, point, layers, CloudCoverageOverride::from_base(base)).apply(base)
}

#[cfg(feature = "runtime-render")]
pub(crate) fn for_query(
    world: &acacia_ecs::World,
    base: &VolumetricClouds,
    zones: Option<&acacia_render::CurrentRenderZones>,
) -> VolumetricClouds {
    zones.map_or_else(
        || base.clone(),
        |zones| {
            zones
                .evaluate(world, CloudCoverageOverride::from_base(base))
                .apply(base)
        },
    )
}
