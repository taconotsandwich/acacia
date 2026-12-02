use acacia_ecs::World;
use acacia_zone::{ZoneOverrideRegistry, Zones};

pub struct ZoneOverrides;

impl ZoneOverrides {
    pub fn register(world: &mut World) {
        Zones::install(world);
        let registry = world.resource::<ZoneOverrideRegistry>();
        let batch = registry
            .begin_registration("acacia-environment")
            .expect("package zone owner");
        batch
            .register::<crate::AtmosphereOverride>()
            .expect("package zone schema");
        batch
            .register::<crate::CloudCoverageOverride>()
            .expect("package zone schema");
        batch.commit().expect("package zone schema registration");
    }
}
