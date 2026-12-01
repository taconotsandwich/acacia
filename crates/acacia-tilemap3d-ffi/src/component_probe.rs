pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        82 => acacia_scripting_ffi::component_exists!(82, world, entity, acacia_tilemap::tilemap3d::Tilemap3D),
        _ => None,
    }
}
