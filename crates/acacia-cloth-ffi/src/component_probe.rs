pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        11 => acacia_scripting_ffi::component_exists!(11, world, entity, acacia_cloth::ClothData),
        _ => None,
    }
}
