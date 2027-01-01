use acacia_scripting_ffi::component_exists;

pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        56 => component_exists!(56, world, entity, acacia_navigation3d::NavMeshAgent3D),
        57 => component_exists!(57, world, entity, acacia_navigation3d::NavMeshSurface3D),
        58 => component_exists!(58, world, entity, acacia_navigation3d::NavMeshObstacle3D),
        101 => component_exists!(101, world, entity, acacia_navigation3d::OffMeshLink),
        _ => None,
    }
}
