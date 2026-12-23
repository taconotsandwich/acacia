use acacia_ecs::World;
use acacia_zone::engine::install_zones;
use acacia_zone::{ZoneOverride, ZoneOverrideRegistry};

pub(crate) struct ZoneOverrides;

impl ZoneOverrides {
    /// Registers the environment's zone overrides once per world.
    pub(crate) fn register(world: &mut World) {
        install_zones(world);
        let registry = world.resource::<ZoneOverrideRegistry>();
        if acacia_zone::engine::bind_zone_type(&registry, &crate::AtmosphereOverride::schema().type_name).is_ok() {
            return;
        }
        let batch =
            acacia_zone::engine::begin_zone_registration(&registry, "acacia-environment").expect("package zone owner");
        batch
            .register::<crate::AtmosphereOverride>()
            .expect("package zone schema");
        batch
            .register::<crate::VolumetricCloudsOverride>()
            .expect("package zone schema");
        batch.commit().expect("package zone schema registration");
    }
}
