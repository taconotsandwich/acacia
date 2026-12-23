use acacia_ecs::World;
use acacia_zone::ZoneOverrideRegistry;
use acacia_zone::engine::install_zones;

pub(crate) struct ZoneOverrides;

impl ZoneOverrides {
    pub(crate) fn register(world: &mut World) {
        install_zones(world);
        let registry = world.resource::<ZoneOverrideRegistry>();
        let batch =
            acacia_zone::engine::begin_zone_registration(&registry, "acacia-render3d").expect("package zone owner");
        batch
            .register::<crate::ExposureOverride>()
            .expect("package zone schema");
        batch.commit().expect("package zone schema registration");
    }
}
