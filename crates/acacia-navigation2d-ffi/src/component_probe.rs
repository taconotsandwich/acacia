use acacia_scripting_ffi::component_exists;

pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        62 => component_exists!(62, world, entity, acacia_navigation2d::NavMeshAgent2D),
        63 => component_exists!(63, world, entity, acacia_navigation2d::NavMeshSurface2D),
        64 => component_exists!(64, world, entity, acacia_navigation2d::NavMeshObstacle2D),
        _ => None,
    }
}
