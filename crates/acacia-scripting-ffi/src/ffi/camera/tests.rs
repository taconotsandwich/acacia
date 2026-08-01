use super::*;

#[cfg(test)]
mod cases {
    use acacia_ecs::world::World;

    use super::*;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::FfiVec3;

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<acacia_render3d::Camera3D>("Camera3D");
        world
    }

    include!("tests/layout_and_access.rs");
    include!("tests/projection.rs");
    include!("tests/deferred.rs");
}
