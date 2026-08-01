pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<bool> {
    let _ = (world, entity);

    match kind {
        0 => gated_component_exists!(
            feature = "acacia-animation3d",
            world
                .get_component::<acacia_animation3d::components::Animator3D>(entity)
                .is_some()
        ),
        _ => None,
    }
}
