use acacia_ecs::World;
use acacia_zone::ZoneOverrideRegistry;
use acacia_zone::engine::Zones;

pub(crate) struct ZoneOverrides;

impl ZoneOverrides {
    pub(crate) fn register(world: &mut World) {
        Zones::install(world);
        let registry = world.resource::<ZoneOverrideRegistry>();
        let batch = registry
            .begin_registration("acacia-render3d")
            .expect("package zone owner");
        batch
            .register::<crate::ExposureOverride>()
            .expect("package zone schema");
        batch.commit().expect("package zone schema registration");
    }
}
