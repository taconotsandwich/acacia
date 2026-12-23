use acacia_scripting_ffi::component_exists;

pub(crate) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        35 => component_exists!(
            35,
            acacia_physics2d::Rigidbody2D,
            world.get_component::<acacia_physics2d::Rigidbody2D>(entity).is_some()
        ),
        42 => component_exists!(
            42,
            acacia_physics2d::CharacterController2D,
            world
                .get_component::<acacia_physics2d::CharacterController2D>(entity)
                .is_some()
        ),
        43 => component_exists!(
            43,
            acacia_physics2d::Collider2D,
            world.get_component::<acacia_physics2d::Collider2D>(entity).is_some()
        ),
        48 => component_exists!(
            48,
            acacia_physics2d::Joint2D,
            world.get_component::<acacia_physics2d::Joint2D>(entity).is_some()
        ),
        _ => None,
    }
}
