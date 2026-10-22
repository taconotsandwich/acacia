pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    let _ = (world, entity);

    match kind {
        0 => gated_component_exists!(
            0,
            feature = "acacia-animation3d",
            acacia_animation3d::components::Animator3D,
            world
                .get_component::<acacia_animation3d::components::Animator3D>(entity)
                .is_some()
        ),
        _ => None,
    }
}
