use acacia_core::SettingOverride;

use crate::VolumetricClouds;

#[derive(Clone, Debug, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.environment.VolumetricClouds", resolve_mode = Ordered)]
#[non_exhaustive]
pub struct VolumetricCloudsOverride {
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(0.0), max: Some(1.0) })]
    pub coverage: SettingOverride<f32>,
}

impl VolumetricCloudsOverride {
    pub fn inherit(coverage: f32) -> Self {
        Self {
            coverage: SettingOverride::inherit(coverage),
        }
    }
    fn from_base(base: &VolumetricClouds) -> Self {
        Self {
            coverage: SettingOverride::inherit(base.coverage),
        }
    }

    #[cfg(feature = "runtime-render")]
    pub(crate) fn apply(&self, base: &VolumetricClouds) -> VolumetricClouds {
        VolumetricClouds {
            coverage: self.coverage.value,
            ..base.clone()
        }
    }

    /// This override with `coverage` set.
    #[must_use]
    pub fn with_coverage(mut self, coverage: SettingOverride<f32>) -> Self {
        self.coverage = coverage;
        self
    }
}

impl Default for VolumetricCloudsOverride {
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
    let base_override = VolumetricCloudsOverride::from_base(base);
    match acacia_zone::engine::query_zones_3d(world, point, acacia_zone::ZoneLayerMask::new(layers)).and_then(|query| {
        acacia_zone::engine::zone_query_resolve_override(&acacia_zone::ZoneQuery::Query3D(query), base_override)
    }) {
        Ok(resolved) => resolved.apply(base),
        Err(error) => {
            tracing::warn!("cloud point zone evaluation failed: {error}");
            base.clone()
        }
    }
}

#[cfg(feature = "runtime-render")]
pub(crate) fn for_query(
    base: &VolumetricClouds,
    zones: Option<&acacia_render::CurrentRenderZones>,
) -> VolumetricClouds {
    let Some(zones) = zones else {
        return base.clone();
    };
    let base_override = VolumetricCloudsOverride::from_base(base);
    match acacia_zone::engine::zone_query_resolve_override(&zones.query, base_override) {
        Ok(resolved) => resolved.apply(base),
        Err(error) => {
            tracing::warn!("cloud zone evaluation failed: {error}");
            base.clone()
        }
    }
}
