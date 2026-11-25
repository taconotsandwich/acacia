use super::Lighting2dCommand;

pub(super) fn apply(world: &mut acacia_ecs::World, cmd: Lighting2dCommand) {
    match cmd {
        Lighting2dCommand::SetLight2D { entity, data } => {
            if world.is_alive(entity) && crate::validate_light2d(&data).is_ok() {
                crate::write_light2d(world, entity, &data);
            }
        }
        Lighting2dCommand::SetShadowCaster2D { entity, shape } => {
            if world.is_alive(entity)
                && let Some(sc) = world.get_component_mut::<acacia_light2d::ShadowCaster2D>(entity)
            {
                sc.shape = shape;
            }
        }
    }
}
