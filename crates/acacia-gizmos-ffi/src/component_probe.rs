use acacia_scripting_ffi::component_exists;

pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        99 => component_exists!(99, world, entity, acacia_gizmos::GizmoRenderer2D),
        100 => component_exists!(100, world, entity, acacia_gizmos::GizmoRenderer3D),
        _ => None,
    }
}
