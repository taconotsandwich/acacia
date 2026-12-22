use acacia_ecs::World;
use acacia_zone::engine::Zones;
use acacia_zone::{ZoneOverride, ZoneOverrideRegistry};

pub(crate) struct ZoneOverrides;

impl ZoneOverrides {
    /// Registers the environment's zone overrides once per world.
    pub(crate) fn register(world: &mut World) {
        Zones::install(world);
        let registry = world.resource::<ZoneOverrideRegistry>();
        if registry.bind(&crate::AtmosphereOverride::schema().type_name).is_ok() {
            return;
        }
        let batch = registry
            .begin_registration("acacia-environment")
            .expect("package zone owner");
        batch
            .register::<crate::AtmosphereOverride>()
            .expect("package zone schema");
        batch
            .register::<crate::VolumetricCloudsOverride>()
            .expect("package zone schema");
        batch.commit().expect("package zone schema registration");
    }
}
