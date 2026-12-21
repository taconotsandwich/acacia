use acacia_ecs::{Resource, World};
use acacia_zone::engine::Zones;
use acacia_zone::{ZoneOverrideRegistry, ZoneType};

#[derive(Clone)]
pub(crate) struct MaterialZoneBindings {
    pub(crate) contact_shadows: ZoneType<crate::ContactShadowOverride>,
}

impl Resource for MaterialZoneBindings {}

pub struct ZoneOverrides;

impl ZoneOverrides {
    pub fn register(world: &mut World) {
        Zones::install(world);
        let contact_shadows = {
            let registry = world.resource::<ZoneOverrideRegistry>();
            let batch = registry
                .begin_registration("acacia-material")
                .expect("package zone owner");
            let contact_shadows = batch
                .register::<crate::ContactShadowOverride>()
                .expect("package zone schema");
            batch.commit().expect("package zone schema registration");
            contact_shadows
        };
        world.insert_resource(MaterialZoneBindings { contact_shadows });
    }
}
