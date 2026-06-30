pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<bool> {
    match kind {
        33 => Some(
            world
                .get_component::<acacia_ecs::transform3d::LocalTransform3D>(entity)
                .is_some(),
        ),
        53 => Some(
            world
                .get_component::<acacia_ecs::transform2d::LocalTransform2D>(entity)
                .is_some(),
        ),
        _ => None,
    }
}
