use super::Render2dCommand;

pub(super) fn apply(world: &mut acacia_ecs::World, cmd: Render2dCommand) {
    let _ = world;
    match cmd {
        Render2dCommand::SetLight2D { entity, data } => {
            #[cfg(feature = "acacia-lighting2d")]
            if world.is_alive(entity) && crate::ffi::light2d::validate_light2d(&data).is_ok() {
                crate::ffi::light2d::write_light2d(world, entity, &data);
            }
            #[cfg(not(feature = "acacia-lighting2d"))]
            let _ = (entity, data);
        }
        Render2dCommand::SetShadowCaster2D { entity, shape } => {
            #[cfg(feature = "acacia-lighting2d")]
            if world.is_alive(entity) {
                if let Some(sc) = world.get_component_mut::<acacia_light2d::ShadowCaster2D>(entity)
                {
                    sc.shape = shape;
                }
            }
            #[cfg(not(feature = "acacia-lighting2d"))]
            let _ = (entity, shape);
        }
    }
}
