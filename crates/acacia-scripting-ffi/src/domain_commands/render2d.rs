use super::Render2dCommand;

pub(super) fn apply(world: &mut acacia_ecs::World, cmd: Render2dCommand) {
    match cmd {
        Render2dCommand::SetLight2D { entity, data } => {
            #[cfg(feature = "acacia-light2d")]
            if world.is_alive(entity) && crate::ffi::light2d::validate_light2d(&data).is_ok() {
                crate::ffi::light2d::write_light2d(world, entity, &data);
            }
            #[cfg(not(feature = "acacia-light2d"))]
            let _ = (entity, data);
        }
        Render2dCommand::SetShadowCaster2D { entity, shape } => {
            #[cfg(feature = "acacia-light2d")]
            if world.is_alive(entity) {
                if let Some(sc) = world.get_component_mut::<acacia_light2d::ShadowCaster2D>(entity)
                {
                    sc.shape = shape;
                }
            }
            #[cfg(not(feature = "acacia-light2d"))]
            let _ = (entity, shape);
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
        #[cfg(feature = "acacia-tilemap")]
        Render2dCommand::SetTilemapTile { entity, x, y, tile } => {
            if world.is_alive(entity) {
                if let Some(tilemap) = world.get_component_mut::<acacia_tilemap::Tilemap>(entity) {
                    let _ = tilemap.set_tile(x, y, tile);
                }
            }
        }
    }
}
