use acacia_scripting_ffi::component_exists;

pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        32 => component_exists!(32, acacia_render2d::SpriteRenderer, {
            use crate::overlays::overlay_get_sprite_renderer;
            use acacia_scripting_core::script_commands::is_deferred;

            is_deferred()
                .then(|| overlay_get_sprite_renderer(entity))
                .flatten()
                .and_then(|pending| pending.present)
                .unwrap_or_else(|| world.get_component::<acacia_render2d::SpriteRenderer>(entity).is_some())
        }),
        34 => component_exists!(34, world, entity, acacia_render2d::Camera2D),
        87 => component_exists!(87, acacia_render2d::ParallaxLayer, {
            use crate::overlays::overlay_get_parallax_layer;
            use acacia_scripting_core::script_commands::is_deferred;

            is_deferred()
                .then(|| overlay_get_parallax_layer(entity))
                .flatten()
                .map(|pending| pending.layer.is_some())
                .unwrap_or_else(|| world.get_component::<acacia_render2d::ParallaxLayer>(entity).is_some())
        }),
        88 => component_exists!(88, world, entity, acacia_render2d::SortingGroup),
        89 => component_exists!(89, world, entity, acacia_render2d::SpriteMask),
        _ => None,
    }
}
