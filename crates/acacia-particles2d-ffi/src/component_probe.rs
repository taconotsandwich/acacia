pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        59 => acacia_scripting_ffi::component_exists!(59, world, entity, acacia_particles2d::CpuParticleSystem2D),
        67 => acacia_scripting_ffi::component_exists!(67, world, entity, acacia_particles2d::GpuParticleSystem2D),
        _ => None,
    }
}
