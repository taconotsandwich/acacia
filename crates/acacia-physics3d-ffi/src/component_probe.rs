use acacia_scripting_ffi::component_exists;

pub(crate) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        3 => component_exists!(
            3,
            acacia_physics3d::Collider3D,
            world.get_component::<acacia_physics3d::Collider3D>(entity).is_some()
        ),
        10 => component_exists!(
            10,
            acacia_physics3d::CharacterController3D,
            world
                .get_component::<acacia_physics3d::CharacterController3D>(entity)
                .is_some()
        ),
        19 => component_exists!(
            19,
            acacia_physics3d::Rigidbody3D,
            world.get_component::<acacia_physics3d::Rigidbody3D>(entity).is_some()
        ),
        21 => component_exists!(
            21,
            acacia_physics3d::Joint3D,
            world.get_component::<acacia_physics3d::Joint3D>(entity).is_some()
        ),
        _ => None,
    }
}
