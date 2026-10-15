pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    let _ = (world, entity);

    match kind {
        31 | 60 => gated_component_exists!(
            feature = "acacia-particles3d",
            acacia_vfx::ParticleSystem3D,
            world
                .get_component::<acacia_vfx::ParticleSystem3D>(entity)
                .is_some()
        ),
        59 => gated_component_exists!(
            feature = "acacia-particles2d",
            acacia_vfx::ParticleSystem2D,
            world
                .get_component::<acacia_vfx::ParticleSystem2D>(entity)
                .is_some()
        ),
        _ => None,
    }
}
