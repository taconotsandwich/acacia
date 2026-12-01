use acacia_scripting_ffi::component_exists;

pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        76 => component_exists!(76, world, entity, acacia_terrain::Terrain3D),
        77 => component_exists!(77, world, entity, acacia_terrain::TerrainStreamingSource),
        _ => None,
    }
}
