use acacia_scripting_ffi::component_exists;

pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        32 => component_exists!(32, world, entity, acacia_render2d::SpriteRenderer),
        34 => component_exists!(34, world, entity, acacia_render2d::Camera2D),
        87 => component_exists!(87, world, entity, acacia_render2d::ParallaxLayer),
        88 => component_exists!(88, world, entity, acacia_render2d::SortingGroup),
        89 => component_exists!(89, world, entity, acacia_render2d::SpriteMask),
        _ => None,
    }
}
