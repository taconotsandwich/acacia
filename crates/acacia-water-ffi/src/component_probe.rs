use acacia_scripting_ffi::component_exists;

pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        78 => component_exists!(78, world, entity, acacia_water::WaterSurface),
        79 => component_exists!(79, world, entity, acacia_water::Buoyancy),
        _ => None,
    }
}
