#[cfg(feature = "runtime-render")]
use acacia_ecs::Resource;
use acacia_ecs::World;
#[cfg(feature = "runtime-render")]
use acacia_zone::ZoneType;
use acacia_zone::{ZoneOverrideRegistry, Zones};

#[cfg(feature = "runtime-render")]
#[derive(Clone)]
pub(crate) struct EnvironmentZoneBindings {
    pub(crate) atmosphere: ZoneType<crate::AtmosphereOverride>,
    pub(crate) cloud_coverage: ZoneType<crate::CloudCoverageOverride>,
}

#[cfg(feature = "runtime-render")]
impl Resource for EnvironmentZoneBindings {}

pub(crate) struct ZoneOverrides;

impl ZoneOverrides {
    pub(crate) fn register(world: &mut World) {
        Zones::install(world);
        let (atmosphere, cloud_coverage) = {
            let registry = world.resource::<ZoneOverrideRegistry>();
            let batch = registry
                .begin_registration("acacia-environment")
                .expect("package zone owner");
            let atmosphere = batch
                .register::<crate::AtmosphereOverride>()
                .expect("package zone schema");
            let cloud_coverage = batch
                .register::<crate::CloudCoverageOverride>()
                .expect("package zone schema");
            batch.commit().expect("package zone schema registration");
            (atmosphere, cloud_coverage)
        };
        #[cfg(feature = "runtime-render")]
        world.insert_resource(EnvironmentZoneBindings {
            atmosphere,
            cloud_coverage,
        });
        #[cfg(not(feature = "runtime-render"))]
        let _ = (atmosphere, cloud_coverage);
    }
}
