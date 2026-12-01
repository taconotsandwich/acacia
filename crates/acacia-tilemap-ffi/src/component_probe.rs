pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        61 => acacia_scripting_ffi::component_exists!(61, world, entity, acacia_tilemap::Tilemap2D),
        _ => None,
    }
}
