pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    let _ = (world, entity);

    match kind {
        31 => gated_component_exists!(
            31,
            feature = "acacia-particles3d",
            acacia_vfx::CpuParticleSystem3D,
            world
                .get_component::<acacia_vfx::CpuParticleSystem3D>(entity)
                .is_some()
        ),
        59 => gated_component_exists!(
            59,
            feature = "acacia-particles2d",
            acacia_vfx::CpuParticleSystem2D,
            world
                .get_component::<acacia_vfx::CpuParticleSystem2D>(entity)
                .is_some()
        ),
        66 => gated_component_exists!(
            66,
            feature = "acacia-particles3d",
            acacia_vfx::GpuParticleSystem3D,
            world
                .get_component::<acacia_vfx::GpuParticleSystem3D>(entity)
                .is_some()
        ),
        67 => gated_component_exists!(
            67,
            feature = "acacia-particles2d",
            acacia_vfx::GpuParticleSystem2D,
            world
                .get_component::<acacia_vfx::GpuParticleSystem2D>(entity)
                .is_some()
        ),
        _ => None,
    }
}
