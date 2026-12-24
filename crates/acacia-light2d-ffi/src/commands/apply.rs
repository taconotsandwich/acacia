use super::Lighting2dCommand;

pub(super) fn apply(world: &mut acacia_ecs::World, cmd: Lighting2dCommand) {
    match cmd {
        Lighting2dCommand::SetLight2D { entity, data } => {
            if world.is_alive(entity)
                && let Ok(validated) = crate::validate_light2d(&data)
            {
                crate::write_light2d(world, entity, validated);
            }
        }
        Lighting2dCommand::SetShadowCaster2D { entity, shape } => {
            if world.is_alive(entity)
                && let Some(mut sc) = world.get_component_mut::<acacia_light2d::ShadowCaster>(entity)
            {
                acacia_light2d::engine::apply_set_shadow_caster_shape(&mut sc, shape);
            }
        }
    }
}
