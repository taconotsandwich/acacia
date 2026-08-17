pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<bool> {
    let _ = (world, entity);

    match kind {
        31 | 60 => gated_component_exists!(
            feature = "acacia-particles3d",
            world
                .get_component::<acacia_vfx::emitter::ParticleSystem3D>(entity)
                .is_some()
        ),
        59 => gated_component_exists!(
            feature = "acacia-particles2d",
            world
                .get_component::<acacia_vfx::emitter::ParticleSystem2D>(entity)
                .is_some()
        ),
        _ => None,
    }
}
