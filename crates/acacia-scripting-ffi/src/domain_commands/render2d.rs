use super::DomainCommand;

#[allow(unreachable_patterns)]
pub(super) fn apply(world: &mut acacia_ecs::World, cmd: DomainCommand) -> Option<DomainCommand> {
    match cmd {
        DomainCommand::SetLight2D { entity, data } => {
            if world.is_alive(entity) && crate::ffi::light2d::validate_light2d(&data).is_ok() {
                crate::ffi::light2d::write_light2d(world, entity, &data);
            }
            None
        }
        DomainCommand::SetShadowCaster2D { entity, shape } => {
            if world.is_alive(entity) {
                if let Some(sc) = world.get_component_mut::<acacia_light2d::ShadowCaster2D>(entity)
                {
                    sc.shape = shape;
                }
            }
            None
        }
        DomainCommand::SetSpriteRendererSprite { entity, sprite } => {
            if world.is_alive(entity) {
                crate::ffi::sprite_renderer::write_sprite_renderer_sprite(world, entity, sprite);
            }
            None
        }
        DomainCommand::SetSpriteRendererFlipX { entity, flip } => {
            if world.is_alive(entity) {
                if let Some(renderer) =
                    world.get_component_mut::<acacia_render2d::SpriteRenderer2D>(entity)
                {
                    renderer.flags.set(acacia_render2d::FLAG_FLIP_X, flip);
                }
            }
            None
        }
        DomainCommand::SetSpriteRendererFlipY { entity, flip } => {
            if world.is_alive(entity) {
                if let Some(renderer) =
                    world.get_component_mut::<acacia_render2d::SpriteRenderer2D>(entity)
                {
                    renderer.flags.set(acacia_render2d::FLAG_FLIP_Y, flip);
                }
            }
            None
        }
        DomainCommand::SetSpriteRendererVisible { entity, visible } => {
            if world.is_alive(entity) {
                if let Some(renderer) =
                    world.get_component_mut::<acacia_render2d::SpriteRenderer2D>(entity)
                {
                    renderer.flags.set(acacia_render2d::FLAG_VISIBLE, visible);
                }
            }
            None
        }
        DomainCommand::SetSpriteRendererSortingOrder { entity, order } => {
            if world.is_alive(entity) {
                if let Some(renderer) =
                    world.get_component_mut::<acacia_render2d::SpriteRenderer2D>(entity)
                {
                    renderer.order_in_layer = order;
                }
            }
            None
        }
        DomainCommand::SetTilemapTile { entity, x, y, tile } => {
            if world.is_alive(entity) {
                if let Some(tilemap) = world.get_component_mut::<acacia_tilemap::Tilemap>(entity) {
                    let _ = tilemap.set_tile(x, y, tile);
                }
            }
            None
        }
        #[cfg(feature = "acacia-animation")]
        DomainCommand::PlayAnimator2D { entity, animation } => {
            if world.is_alive(entity) {
                crate::ffi::animator2d::write_play(world, entity, animation);
            }
            None
        }
        #[cfg(feature = "acacia-animation")]
        DomainCommand::PauseAnimator2D { entity } => {
            if world.is_alive(entity) {
                crate::ffi::animator2d::write_pause(world, entity);
            }
            None
        }
        #[cfg(feature = "acacia-animation")]
        DomainCommand::ResumeAnimator2D { entity } => {
            if world.is_alive(entity) {
                crate::ffi::animator2d::write_resume(world, entity);
            }
            None
        }
        #[cfg(feature = "acacia-animation")]
        DomainCommand::SetAnimator2DSpeed { entity, speed } => {
            if world.is_alive(entity) {
                crate::ffi::animator2d::write_speed(world, entity, speed);
            }
            None
        }
        other => Some(other),
    }
}
