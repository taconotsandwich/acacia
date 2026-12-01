pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        31 => acacia_scripting_ffi::component_exists!(31, world, entity, acacia_particles3d::CpuParticleSystem3D),
        66 => acacia_scripting_ffi::component_exists!(66, world, entity, acacia_particles3d::GpuParticleSystem3D),
        _ => None,
    }
}
