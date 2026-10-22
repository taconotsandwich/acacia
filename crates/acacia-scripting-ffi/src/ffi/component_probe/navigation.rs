pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    let _ = (world, entity);

    match kind {
        56 => gated_component_exists!(
            56,
            feature = "acacia-navigation3d",
            acacia_navigation3d::NavMeshAgent3D,
            world
                .get_component::<acacia_navigation3d::NavMeshAgent3D>(entity)
                .is_some()
        ),
        57 => gated_component_exists!(
            57,
            feature = "acacia-navigation3d",
            acacia_navigation3d::NavMeshSurface3D,
            world
                .get_component::<acacia_navigation3d::NavMeshSurface3D>(entity)
                .is_some()
        ),
        58 => gated_component_exists!(
            58,
            feature = "acacia-navigation3d",
            acacia_navigation3d::NavMeshObstacle3D,
            world
                .get_component::<acacia_navigation3d::NavMeshObstacle3D>(entity)
                .is_some()
        ),
        62 => gated_component_exists!(
            62,
            feature = "acacia-navigation2d",
            acacia_navigation2d::NavMeshAgent2D,
            world
                .get_component::<acacia_navigation2d::NavMeshAgent2D>(entity)
                .is_some()
        ),
        63 => gated_component_exists!(
            63,
            feature = "acacia-navigation2d",
            acacia_navigation2d::NavMeshSurface2D,
            world
                .get_component::<acacia_navigation2d::NavMeshSurface2D>(entity)
                .is_some()
        ),
        64 => gated_component_exists!(
            64,
            feature = "acacia-navigation2d",
            acacia_navigation2d::NavMeshObstacle2D,
            world
                .get_component::<acacia_navigation2d::NavMeshObstacle2D>(entity)
                .is_some()
        ),
        _ => None,
    }
}
