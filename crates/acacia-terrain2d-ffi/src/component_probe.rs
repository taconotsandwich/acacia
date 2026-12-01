pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        80 => acacia_scripting_ffi::component_exists!(80, world, entity, acacia_terrain::terrain2d::Terrain2D),
        _ => None,
    }
}
