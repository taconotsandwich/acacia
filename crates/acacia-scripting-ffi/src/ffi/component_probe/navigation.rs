pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<bool> {
    let _ = (world, entity);

    match kind {
        56 => gated_component_exists!(
            feature = "acacia-navigation3d",
            world
                .get_component::<acacia_navigation::NavMeshAgent3D>(entity)
                .is_some()
        ),
        57 => gated_component_exists!(
            feature = "acacia-navigation3d",
            world
                .get_component::<acacia_navigation::NavMeshSurface3D>(entity)
                .is_some()
        ),
        58 => gated_component_exists!(
            feature = "acacia-navigation3d",
            world
                .get_component::<acacia_navigation::NavMeshObstacle3D>(entity)
                .is_some()
        ),
        62 => gated_component_exists!(
            feature = "acacia-navigation2d",
            world
                .get_component::<acacia_navigation::NavMeshAgent2D>(entity)
                .is_some()
        ),
        63 => gated_component_exists!(
            feature = "acacia-navigation2d",
            world
                .get_component::<acacia_navigation::NavMeshSurface2D>(entity)
                .is_some()
        ),
        64 => gated_component_exists!(
            feature = "acacia-navigation2d",
            world
                .get_component::<acacia_navigation::NavMeshObstacle2D>(entity)
                .is_some()
        ),
        _ => None,
    }
}
