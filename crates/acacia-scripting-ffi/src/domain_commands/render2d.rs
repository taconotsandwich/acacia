use super::Render2dCommand;

pub(super) fn apply(world: &mut acacia_ecs::World, cmd: Render2dCommand) {
    match cmd {
        Render2dCommand::SetLight2D { entity, data } => {
            if world.is_alive(entity) && crate::ffi::light2d::validate_light2d(&data).is_ok() {
                crate::ffi::light2d::write_light2d(world, entity, &data);
            }
        }
        Render2dCommand::SetShadowCaster2D { entity, shape } => {
            if world.is_alive(entity) {
                if let Some(sc) = world.get_component_mut::<acacia_light2d::ShadowCaster2D>(entity)
                {
                    sc.shape = shape;
                }
            }
        }
        Render2dCommand::SetSpriteRendererSprite { entity, sprite } => {
            if world.is_alive(entity) {
                crate::ffi::sprite_renderer::write_sprite_renderer_sprite(world, entity, sprite);
            }
        }
        Render2dCommand::SetSpriteRendererFlipX { entity, flip } => {
            if world.is_alive(entity) {
                if let Some(renderer) =
                    world.get_component_mut::<acacia_render2d::SpriteRenderer2D>(entity)
                {
                    renderer.flags.set(acacia_render2d::FLAG_FLIP_X, flip);
                }
            }
        }
        Render2dCommand::SetSpriteRendererFlipY { entity, flip } => {
            if world.is_alive(entity) {
                if let Some(renderer) =
                    world.get_component_mut::<acacia_render2d::SpriteRenderer2D>(entity)
                {
                    renderer.flags.set(acacia_render2d::FLAG_FLIP_Y, flip);
                }
            }
        }
        Render2dCommand::SetSpriteRendererVisible { entity, visible } => {
            if world.is_alive(entity) {
                if let Some(renderer) =
                    world.get_component_mut::<acacia_render2d::SpriteRenderer2D>(entity)
                {
                    renderer.flags.set(acacia_render2d::FLAG_VISIBLE, visible);
                }
            }
        }
        Render2dCommand::SetSpriteRendererSortingOrder { entity, order } => {
            if world.is_alive(entity) {
                if let Some(renderer) =
                    world.get_component_mut::<acacia_render2d::SpriteRenderer2D>(entity)
                {
                    renderer.order_in_layer = order;
                }
            }
        }
        Render2dCommand::SetTilemapTile { entity, x, y, tile } => {
            if world.is_alive(entity) {
                if let Some(tilemap) = world.get_component_mut::<acacia_tilemap::Tilemap>(entity) {
                    let _ = tilemap.set_tile(x, y, tile);
                }
            }
        }
        #[cfg(feature = "acacia-animation")]
        Render2dCommand::PlayAnimator2D { entity, animation } => {
            if world.is_alive(entity) {
                crate::ffi::animator2d::write_play(world, entity, animation);
            }
        }
        #[cfg(feature = "acacia-animation")]
        Render2dCommand::PauseAnimator2D { entity } => {
            if world.is_alive(entity) {
                crate::ffi::animator2d::write_pause(world, entity);
            }
        }
        #[cfg(feature = "acacia-animation")]
        Render2dCommand::ResumeAnimator2D { entity } => {
            if world.is_alive(entity) {
                crate::ffi::animator2d::write_resume(world, entity);
            }
        }
        #[cfg(feature = "acacia-animation")]
        Render2dCommand::SetAnimator2DSpeed { entity, speed } => {
            if world.is_alive(entity) {
                crate::ffi::animator2d::write_speed(world, entity, speed);
            }
        }
    }
}
