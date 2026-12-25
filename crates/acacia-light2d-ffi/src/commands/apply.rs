use super::Lighting2dCommand;

pub(super) fn apply(world: &mut acacia_ecs::World, cmd: Lighting2dCommand) {
    match cmd {
        Lighting2dCommand::SetShadowCaster2D { entity, shape } => {
            if !world.is_alive(entity) {
                return;
            }
            let unchanged = world
                .get_component::<acacia_light2d::ShadowCaster>(entity)
                .is_none_or(|caster| caster.shape() == shape.as_slice());
            if unchanged {
                return;
            }
            if let Some(mut sc) = world.get_component_mut::<acacia_light2d::ShadowCaster>(entity) {
                acacia_light2d::engine::apply_set_shadow_caster_shape(&mut sc, shape);
            }
        }
    }
}
